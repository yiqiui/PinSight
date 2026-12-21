//! Application shell: navigation, capture page, pin board, settings and the
//! background job plumbing.

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender};
use std::time::{Duration, Instant};

use base64::Engine as _;
use chrono::Timelike;
use eframe::CreationContext;
use eframe::egui;
use image::RgbaImage;

use crate::annotate::ImgRect;
use crate::background::{self, Background};
use crate::capture;
use crate::config::BgFit;
use crate::config::PinsSub;
use crate::config::SettingsTab;
use crate::config::{self, Config, Hotkeys as HotkeyConfig};
use crate::fonts::{self, FontKind, FontReport};
use crate::hotkeys::{self, Action, BindingError, Hotkeys};
use crate::i18n::{Lang, Translator};
use crate::longshot::{self, LongShotJob, LongShotUpdate};
use crate::mcp::{self, CapturedImage, McpHandle, PinSummary, StatusInfo, UiCommand};
use crate::overlay::{CaptureSession, Intent, OverlayAction, OverlayOutcome};
use crate::pin::{Pin, PinEvent};
use crate::record::{self, RecordJob, RecordUpdate};
use crate::startup;
use crate::theme::{self, Palette, ThemeMode};
use crate::ui::{self, Icon};
use crate::util;

/// What the last-capture card should do on top of opening the editor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LastEdit {
    Annotate,
    Ocr,
    Translate,
    Ai,
}

/// A success toast is a confirmation, an error toast is something to read, so
/// they get different lifetimes instead of one shared 6 s.
const TOAST_OK_LIFETIME: Duration = Duration::from_millis(2500);
const TOAST_ERR_LIFETIME: Duration = Duration::from_secs(8);
/// A toast that offers Undo has to outlive the reflex to read it: 2.5 s is
/// long enough to nod at "1 deleted" and far too short to notice the button
/// and act. Gmail's undo bar sits there for about ten seconds for the same
/// reason; below that the recovery option might as well not exist.
const TOAST_UNDO_LIFETIME: Duration = Duration::from_secs(10);

fn toast_lifetime(error: bool, undo: bool) -> Duration {
    if error {
        TOAST_ERR_LIFETIME
    } else if undo {
        TOAST_UNDO_LIFETIME
    } else {
        TOAST_OK_LIFETIME
    }
}

/// Sub-pages of the Controls settings tab (mirrors Snipaste: global hotkeys,
/// in-app hotkeys, mouse).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ControlsSub {
    Global,
    AppKeys,
    Mouse,
}

struct Toast {
    text: String,
    error: bool,
    at: Instant,
    /// What an "Undo" button in the toast would revert, if anything.
    ///
    /// Only destructive actions carry one (deleting captures). Gmail-style:
    /// the confirmation and the way back live in the same place, so a
    /// misclick never needs a settings trip or a file-manager recovery.
    undo: Option<ToastUndo>,
}

/// Which hover-only quick action a gallery tile is offering.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TileQuick {
    None,
    Pin,
    Delete,
}

/// Recency bucket a capture falls into, for the gallery's date headers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HistoryBucket {
    Today,
    Yesterday,
    ThisWeek,
    ThisMonth,
    Older,
}

/// Where the gallery's keyboard cursor lands after an arrow press.
///
/// `focus` is the index of the tile the cursor was on (`None` = the user has
/// not pressed an arrow yet), `len` the number of tiles currently shown and
/// `columns` how many fit in a row at the current window width. The result is
/// always a valid index into that list — a shrink (delete, search) can make
/// the old one point past the end.
///
/// Pulled out of the draw loop so the arithmetic is testable without a window:
/// `↑`/`↓` move by a whole row, `←`/`→` by one, and the first press lands on
/// the newest capture (index 0), which is where the eye already is.
fn grid_focus(
    focus: Option<usize>,
    len: usize,
    columns: usize,
    left: bool,
    right: bool,
    up: bool,
    down: bool,
) -> usize {
    if len == 0 {
        return 0;
    }
    let columns = columns.max(1) as isize;
    // No cursor yet: the first arrow press just lands on the newest capture
    // without also stepping off it, so Enter immediately opens what the user
    // is looking at.
    let Some(at) = focus.map(|i| i as isize) else {
        return 0;
    };
    let next = if left {
        at - 1
    } else if right {
        at + 1
    } else if up {
        at - columns
    } else if down {
        at + columns
    } else {
        at
    };
    next.clamp(0, len as isize - 1) as usize
}

/// Bucket a capture by local calendar day, so a capture taken at 23:59 and one
/// at 00:01 land under different headers instead of both reading "today".
///
/// `now` is passed in rather than read inside so the function stays pure and
/// the tests can pin it; the buckets themselves are day counts, not calendar
/// month names, because "this month" would put a capture from three days ago
/// under a different header depending on the date it is looked at.
fn history_bucket(modified: std::time::SystemTime, now: std::time::SystemTime) -> HistoryBucket {
    let Some(days) = local_days_between(modified, now) else {
        return HistoryBucket::Older;
    };
    if days <= 0 {
        HistoryBucket::Today
    } else if days == 1 {
        HistoryBucket::Yesterday
    } else if days <= 6 {
        HistoryBucket::ThisWeek
    } else if days <= 30 {
        HistoryBucket::ThisMonth
    } else {
        HistoryBucket::Older
    }
}

/// Whole local calendar days from `then` to `now`. `None` when either
/// timestamp cannot be turned into a local date (a capture file dated before
/// the epoch, or a clock far enough out that `chrono` refuses it).
fn local_days_between(then: std::time::SystemTime, now: std::time::SystemTime) -> Option<i64> {
    use chrono::{Local, TimeZone};
    let to_date = |t: std::time::SystemTime| -> Option<chrono::NaiveDate> {
        let stamp = i64::try_from(t.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs()).ok()?;
        Local
            .timestamp_opt(stamp, 0)
            .single()
            .map(|dt| dt.date_naive())
    };
    Some((to_date(now)? - to_date(then)?).num_days())
}

fn bucket_label(bucket: HistoryBucket, t: &crate::i18n::Strings) -> &'static str {
    match bucket {
        HistoryBucket::Today => t.hist_today,
        HistoryBucket::Yesterday => t.hist_yesterday,
        HistoryBucket::ThisWeek => t.hist_week,
        HistoryBucket::ThisMonth => t.hist_month,
        HistoryBucket::Older => t.hist_older,
    }
}

/// A revertable delete: files that moved into the trash, plus where they came
/// from, so the undo puts each one back in its original folder.
struct ToastUndo {
    /// `(trashed path, original path)` pairs, in the order they were deleted.
    files: Vec<(PathBuf, PathBuf)>,
}

/// State of the "trim the recording" dialog shown after a recording ends.
struct TrimDialog {
    path: PathBuf,
    /// Estimated length in seconds (`frames / fps`) of the source video.
    duration: f64,
    start: f64,
    end: f64,
    /// Some(receiver) while ffmpeg / the GIF editor works off-thread.
    busy: Option<std::sync::mpsc::Receiver<Result<PathBuf, String>>>,
}

impl TrimDialog {
    fn new(path: PathBuf, duration: f64) -> Self {
        Self {
            path,
            duration,
            start: 0.0,
            end: duration,
            busy: None,
        }
    }
}

enum AreaJob {
    Overlay(Intent),
    FullCopy,
    /// Grab the last overlay selection again, without re-selecting
    /// (Snipaste's "repeat last area"). The payload decides what happens
    /// to the new frame.
    Repeat(RepeatAction),
    /// Snap the UI control under the cursor (smart / control-level capture):
    /// detect its rect, grab it, and open the editor on it.
    Control,
    /// Capture the text / table / image selection in the frontmost app.
    Selection(crate::selection::Selection),
}

/// Which hotkey slot the recorder writes into.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotkeyTarget {
    /// A row in the main hotkey table (index into the settings fields).
    Main(usize),
    /// The hotkey of the pin group with this id.
    Group(u32),
}

/// What to do with the frame produced by [`AreaJob::Repeat`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RepeatAction {
    Copy,
    Save,
    Pin,
}

struct PendingArea {
    job: AreaJob,
    at: Instant,
}

struct PendingMcpCapture {
    monitor_id: Option<u32>,
    region: Option<util::PhysRect>,
    save: bool,
    return_base64: bool,
    reply: std::sync::mpsc::Sender<Result<CapturedImage, String>>,
    at: Instant,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Page {
    Capture,
    History,
    Pins,
    Settings,
    /// GIF editor: trim, crop, add text, convert to MP4.
    Gif,
}

/// One image file found in the save directory, for the gallery page.
#[derive(Clone)]
struct HistoryFile {
    path: PathBuf,
    modified: std::time::SystemTime,
}

/// Gallery search query plus its background OCR index (#132).
struct HistorySearch {
    query: String,
    index: crate::ocr_text::OcrSearch,
}

/// Commands the native tray menu can send back into the UI loop. Only Windows
/// builds one, so the variants look unused everywhere else.
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TrayCommand {
    CaptureArea,
    CaptureFull,
    PinClipboard,
    LongCapture,
    Record,
    SaveLast,
    /// Show or hide every open pin at once.
    TogglePins,
    /// Bring a specific pin to the front (the "Pins" submenu).
    FocusPin(u64),
    /// Arrange every open pin into a non-overlapping grid.
    TilePins,
    /// Round every open pin's position to the configured grid.
    SnapPinsToGrid,
    /// Show or hide every pin in a group.
    ToggleGroup(u32),
    /// Reopen the most recently closed pin.
    RestorePin,
    /// Drop the capture history.
    ClearHistory,
    /// Re-grab the last selection and copy/save/pin it.
    RepeatLast(RepeatAction),
    /// Temporarily release every global hotkey.
    ToggleHotkeys,
    /// Snap the UI control under the cursor (smart / control-level capture).
    CaptureControl,
    /// Capture the current selection in the frontmost app.
    CaptureSelection,
    /// Ask the vision model about the last capture.
    AiLast,
    /// Open the releases page in the browser.
    CheckUpdate,
    /// Relaunch the process.
    Restart,
    /// Open the settings window on the Updates tab.
    ShowSettings,
    /// Open the documentation in the browser.
    Help,
    ShowWindow,
    Quit,
    /// Open the in-app GIF editor page.
    EditGif,
    /// Record a voice note from the tray.
    RecordVoice,
    /// Open the QR code generator window.
    QrGenerator,
    /// Reopen the post-recording trim dialog for the last video.
    TrimLastVideo,
}

/// A pin that was closed: enough to recreate it exactly where it was.
struct ClosedPin {
    image: Arc<RgbaImage>,
    x: i32,
    y: i32,
    w: u32,
    h: u32,
    group: u32,
}

/// State for the in-app GIF editor page.
struct GifEditorState {
    input: String,
    /// 0 = trim, 1 = crop, 2 = text, 3 = mp4.
    op: u8,
    start: u32,
    end: u32,
    x: u32,
    y: u32,
    w: u32,
    h: u32,
    text: String,
    font_size: u32,
    /// 0..=4 → TextPos variants.
    pos: u8,
    speed: i32,
    output: String,
    status: Option<(String, bool)>,
}

impl Default for GifEditorState {
    fn default() -> Self {
        Self {
            input: String::new(),
            op: 0,
            start: 0,
            end: 0,
            x: 0,
            y: 0,
            w: 0,
            h: 0,
            text: String::new(),
            font_size: 32,
            pos: 3,
            speed: 10,
            output: String::new(),
            status: None,
        }
    }
}

/// State machine for the Updates tab.
enum UpdateUi {
    Idle,
    Checking,
    /// A check finished; availability and the changelog live in `update_report`.
    Ready,
    Downloading,
    Downloaded(PathBuf),
    Error(String),
}

/// A pending config-directory change, shown as a modal.
enum ConfigMove {
    /// Ask whether to copy the existing files to the chosen folder.
    Confirm { dir: PathBuf },
    /// Done; offer to restart so the new folder takes effect.
    Done { dir: PathBuf },
}

pub struct PinSightApp {
    pub(crate) config: Config,
    pub(crate) hotkeys: Hotkeys,
    /// Index of the in-app shortcut row currently being recorded.
    recording_app_key: Option<usize>,
    /// Which sub-page of the Controls settings tab is showing.
    controls_sub: ControlsSub,
    /// Which sub-page of the Pins settings tab is showing.
    pins_sub: PinsSub,
    /// When the process started, for the one-shot idle working-set trim.
    started: std::time::Instant,
    /// Number of startup working-set trims already done (0, 1 or 2).
    #[cfg(windows)]
    startup_trims: u8,
    #[cfg(windows)]
    last_trim: std::time::Instant,
    tr: Translator,
    mcp_handle: Option<McpHandle>,
    /// Loopback HTTP MCP endpoint, when the setting is on and the bind worked.
    mcp_http: Option<mcp::McpHttp>,
    /// Why the HTTP endpoint is not running, if the user asked for it and it
    /// failed (port in use, permission, …).
    mcp_http_error: Option<String>,
    /// Requests answered by the MCP server(s) this session.
    mcp_requests: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    /// Repaint hook handed to MCP transports started later from the settings.
    mcp_wake: mcp::Wake,
    /// Set right after the user switches stdio off, to explain that already
    /// connected clients keep their old session. Hidden in the default-off
    /// state so the panel is not noisy on a fresh profile.
    mcp_stdio_just_stopped: bool,
    /// In-flight "test connection" job for the AI tab, plus its settled result:
    /// `(ok, message)`. The flag is kept separately because a success is judged
    /// by more than the text, and the text is localised — comparing against an
    /// i18n string breaks the moment the language changes mid-test.
    ai_test_rx: Option<std::sync::mpsc::Receiver<Result<String, String>>>,
    ai_test_result: Option<(bool, String)>,
    /// Whether the home result Action Bar's "More" overflow row is showing.
    action_more_open: bool,
    /// Sender half of the MCP -> UI channel, kept so a transport can be started
    /// from the settings page without restarting the app.
    ui_tx: Sender<UiCommand>,
    ui_rx: Option<Receiver<UiCommand>>,
    capture: Option<CaptureSession>,
    pins: Vec<Pin>,
    pin_tx: Sender<PinEvent>,
    pin_rx: Receiver<PinEvent>,
    /// Active upload job, if any. The HTTP call runs on a worker thread so the
    /// GUI never blocks; this channel carries the resulting link (or error
    /// string) back.
    upload_rx: Option<std::sync::mpsc::Receiver<Result<String, String>>>,
    /// Batch gallery upload: one result with all successful share links.
    batch_upload_rx: Option<std::sync::mpsc::Receiver<Result<Vec<String>, String>>>,
    /// GIF editor state and its background job channel.
    gif_editor: GifEditorState,
    gif_rx: Option<std::sync::mpsc::Receiver<Result<std::path::PathBuf, String>>>,
    /// Background voice-note recording result channel.
    voice_rx: Option<std::sync::mpsc::Receiver<Result<std::path::PathBuf, String>>>,
    /// Background history->PDF export. Decoding every selected capture and
    /// building the PDF is far too heavy for the UI thread; the worker sends
    /// back the number of exported pages (or an error) for a toast.
    pdf_rx: Option<std::sync::mpsc::Receiver<Result<usize, String>>>,
    // ---- unattended capture automation ------------------------------------
    /// When the last scheduled capture fired. Drives the interval/daily
    /// countdown; reset when automation is toggled on.
    auto_last_fire: std::time::Instant,
    /// When the region monitor last sampled a frame. Separate from
    /// `auto_last_fire` so a fast sampling cadence does not reset the scheduled
    /// firing countdown (and vice versa).
    auto_last_sample: std::time::Instant,
    /// Previous sampled frame for region-change detection, kept only while the
    /// monitor is enabled so an idle app does not hold a full-screen buffer.
    auto_prev_frame: Option<RgbaImage>,
    /// Automatic captures performed this session, checked against
    /// `config.automation.max_captures` (0 = unlimited).
    auto_count: u32,
    /// In-flight automation worker. `Some` means a tick is running; the loop
    /// will not start another until it reports back.
    auto_rx: Option<std::sync::mpsc::Receiver<Result<crate::autorun::AutoTick, String>>>,
    /// Set when automation is disabled, so an in-flight tick's worker stops
    /// before performing more side effects (save/upload). Reset per tick.
    auto_cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
    next_pin_id: u64,
    root_restore: Option<egui::Pos2>,
    /// Pins temporarily hidden for a headless MCP capture, with the visibility
    /// each pin had before. Restored immediately after the grab so the user's
    /// pinboard looks exactly the same afterwards.
    pins_hidden_for_capture: Vec<(u64, bool)>,
    pending_area: Option<PendingArea>,
    /// Whether the main window has already been parked for the pending capture.
    /// A delayed capture parks only when its countdown ends, so the user can
    /// still see the countdown toast until then.
    pending_parked: bool,
    pending_park_at: Option<Instant>,
    /// Open window-capture picker, if any. Holds the enumerated windows so the
    /// list is stable while the modal is open.
    window_picker: Option<Vec<crate::capture::WindowInfo>>,
    /// Cached gallery listing, refreshed at most once a second so a big capture
    /// folder is not re-read on every frame.
    history_scan: Option<(Instant, Vec<HistoryFile>)>,
    /// Gallery items the user ticked for batch export to PDF.
    history_selection: std::collections::HashSet<PathBuf>,
    /// Two-step guard for deleting the ticked gallery items: the first press
    /// arms it, the second (within the same selection) actually deletes. Reset
    /// whenever the selection changes so it can never delete stale ticks.
    history_delete_armed: bool,
    /// Two-step guard for "clear the whole gallery". Same rule as
    /// [`Self::history_delete_armed`] but for every capture in the folder:
    /// clearing a screenshot archive is the single most destructive thing the
    /// app can do, so it never happens on one press.
    history_clear_armed: bool,
    /// Draft base name for the batch-rename dialog (None = dialog closed).
    history_rename: Option<String>,
    /// Gallery search box + the background OCR index backing it (#132).
    history_search: HistorySearch,
    /// Set by the global find shortcut: the next frame gives the gallery
    /// search box keyboard focus, because the box does not exist yet when the
    /// key is pressed (the History page has to be drawn first).
    focus_history_search: bool,
    /// Which gallery tile the keyboard is on, as an index into the filtered
    /// list (0 = the newest capture). `None` = no keyboard focus in the grid.
    ///
    /// Photos, Finder and every web gallery let you arrow through the grid;
    /// before this, PinSight's gallery could only be navigated with the mouse.
    /// `None` is important: without it the keyboard cursor would appear on
    /// every visit and steal the Enter key from whatever else is focused.
    history_focus: Option<usize>,
    /// Latest inner size of the main window, sampled each frame so `on_exit`
    /// can persist it without asking the context anything after teardown.
    last_window_size: Option<[f32; 2]>,
    pending_mcp: Option<PendingMcpCapture>,
    long_job: Option<LongShotJob>,
    record_job: Option<RecordJob>,
    /// Frames since a HUD job started. `set_capture_exclusion` is re-asserted
    /// for the first second so a freshly created pill window is covered, then
    /// stopped: calling `SetWindowDisplayAffinity` every frame made the pill
    /// jitter and the hovered cursor flicker.
    hud_exclude_frames: u32,
    /// Updates tab state machine.
    update_state: UpdateUi,
    /// Pending GitHub release check (runs on a worker thread).
    update_check_rx: Option<std::sync::mpsc::Receiver<Result<crate::update::Report, String>>>,
    /// Latest check result: running version + every release for the changelog.
    update_report: Option<crate::update::Report>,
    /// In-flight download.
    update_dl: Option<crate::update::DownloadJob>,
    /// Whether the one-shot startup check already ran.
    update_startup_checked: bool,
    /// Pending config-directory change (confirmation, then restart prompt).
    config_move: Option<ConfigMove>,
    /// Annotation layer over the running recording, open while the user draws.
    mark_layer: Option<crate::marklayer::MarkLayer>,
    /// Post-recording trim dialog and the last video (path + estimated length)
    /// so the tray can reopen the dialog later.
    trim_dialog: Option<TrimDialog>,
    last_video: Option<(PathBuf, f64)>,
    toast: Option<Toast>,
    last_image: Option<Arc<RgbaImage>>,
    /// Recent captures, newest first. Bounded so a long session cannot grow
    /// the resident set without limit.
    history: Vec<Arc<RgbaImage>>,
    /// Pins the user closed, newest last, so they can be brought back.
    closed_pins: std::collections::VecDeque<ClosedPin>,
    /// Open colour dialog, if any.
    picker: Option<crate::picker::ColorPicker>,
    /// Installed font families, enumerated on first use and cached.
    font_families: Option<Vec<(String, std::path::PathBuf)>>,
    /// Group that new pins join, and the group the pins page shows.
    active_group: u32,
    /// Group name being typed in the rename box, if any.
    group_rename: Option<(u32, String)>,
    last_saved: Option<PathBuf>,
    ffmpeg: bool,
    // ---- view state -------------------------------------------------------
    page: Page,
    textures: HashMap<String, egui::TextureHandle>,
    /// Insertion order of gallery thumbnails, for a bounded GPU-texture cache.
    /// Without a cap a few thousand captures retain every 168×112 RGBA texture
    /// for the whole session (tens of MB) even after scrolling far away.
    hist_texture_order: VecDeque<String>,
    font_report: FontReport,
    hotkey_draft: HotkeyConfig,
    save_dir_draft: String,
    name_template_draft: String,
    /// Editable text for the automation daily-times / workflow lists. Kept as
    /// raw strings so typing a partial token (e.g. `09:`) is not destroyed by
    /// re-parsing on every frame; parsed into the config on change.
    auto_daily_draft: String,
    auto_workflow_draft: String,
    font_path_draft: String,
    last_capture_at: Option<Instant>,
    /// Monitor id + physical rectangle of the last overlay selection, for
    /// "repeat last capture" (grab the same area without re-selecting).
    last_region: Option<(u32, crate::util::PhysRect)>,
    /// Decoded + blurred custom wallpaper, when the user picked one.
    background: Option<Background>,
    /// Taskbar icon queued by [`Self::apply_window_icon`]. egui's
    /// `ViewportCommand::Icon` only reaches the SMALL (title-bar) icon; the
    /// taskbar uses the BIG icon channel, which egui never touches, so the
    /// pixels are drained in `ui()` where the winit window handle is
    /// available. Outer `Some` = an update is pending; inner `None` = fall
    /// back to the embedded colour icon.
    pending_taskbar_icon: Option<Option<(u32, u32, Vec<u8>)>>,
    /// The single-instance slot. Released (dropped) right before a restart
    /// spawns the fresh process: otherwise the new instance sees the mutex
    /// still held by this dying one, gives up, and a restart becomes a quit.
    instance_guard: Option<crate::single_instance::Guard>,
    settings_tab: SettingsTab,
    /// Index of the hotkey row currently recording a combination, if any.
    /// Which hotkey slot the recorder is armed for, if any.
    recording_hotkey: Option<HotkeyTarget>,
    /// Set while the tray menu is open so the click that dismisses it does not
    /// also fall through to the UI.
    tray_rx: Option<Receiver<TrayCommand>>,
    /// Set by the tray's "Quit" item so the close it triggers is not turned
    /// into "hide to tray" by [`Self::handle_close_request`].
    quitting: bool,
    /// QR code generator window: whether it is open, the user's text, and the
    /// rendered preview image (regenerated on every text change).
    qr_gen_open: bool,
    qr_gen_text: String,
    /// Text the preview was last rendered from, so we only regenerate on change.
    qr_gen_src: String,
    qr_gen_img: Option<Arc<RgbaImage>>,
    /// Cached egui texture for the preview. Rebuilt only when the rendered
    /// image changes — uploading a new GPU texture every frame is wasteful.
    qr_gen_tex: Option<egui::TextureHandle>,
    /// Live tray icon. `None` when the shell refused it or the platform has
    /// no notification area. Windows uses native Win32; mac/Linux use tray-icon.
    tray: Option<crate::tray::Tray>,
    /// Cache of the state the tray labels depend on, so the menu is only
    /// rebuilt when something actually changed.
    /// Everything the tray rows are derived from, so a stale copy is never
    /// shown: pin count, global hide, hotkeys, enhanced menu, and the group
    /// table (ids, names, hidden flags).
    #[allow(clippy::type_complexity)]
    tray_sig: (Vec<u64>, bool, bool, bool, Vec<(u32, String, bool)>),
}

/// Whether a recorder currently owns keyboard input. A hotkey recorder is
/// capturing the combination the user is pressing, so no global hotkey may
/// fire on it — the OS-level shortcut would swallow the very keypress the
/// recorder is waiting for, and the action would run instead of the binding
/// being set.
fn recorder_owns_input(recording_hotkey: bool, recording_app_key: bool) -> bool {
    recording_hotkey || recording_app_key
}

impl PinSightApp {
    pub fn new(
        cc: &CreationContext<'_>,
        config: Config,
        mcp_mode: bool,
        instance_guard: Option<crate::single_instance::Guard>,
        config_reset: Option<PathBuf>,
    ) -> Self {
        let tr = Translator::new(config.lang);
        // HDR-aware capture routing is a capture-pipeline decision, so it is
        // pushed into `capture` once at startup and again on every toggle.
        crate::capture::set_prefer_sdr_on_hdr(config.hdr_fix);
        // eframe asks the GL driver for its limit (often 16k) and the glyph
        // atlas is allocated as `max_texture_side × growing height`. Capping it
        // keeps that allocation in the low megabytes; the largest texture we
        // ever upload is a 420 px thumbnail.
        cc.egui_ctx.all_styles_mut(|style| {
            let limit = style.visuals.text_options.max_texture_side.min(4096);
            style.visuals.text_options.max_texture_side = limit;
        });
        theme::apply(
            &cc.egui_ctx,
            config.theme,
            config.accent,
            config.accent_custom,
            config.ui_prefs.liquid_glass,
        );
        let font_report = fonts::apply(
            &cc.egui_ctx,
            config.lang,
            config.font,
            config.font_path.as_deref(),
            config.font_family.as_deref(),
            config.font_size_pt,
        );

        if let Err(err) = config.ensure_save_dir() {
            tracing::warn!(%err, "could not create output folder");
        }
        let mut hotkeys = Hotkeys::register(&config.hotkeys, &config.pin_groups);
        // Make hotkey presses wake the UI loop themselves: without this, a
        // press while the window is idle/occluded/minimized waits for the next
        // frame that may never come (issue #1).
        crate::hotkeys::install_wake(cc.egui_ctx.clone());
        // Honour "hotkeys disabled" from the last session: registering above
        // succeeds regardless, so release them again when the user turned the
        // feature off.
        if !config.hotkeys_enabled {
            hotkeys.unbind_all();
        }

        let (ui_tx, ui_rx) = std::sync::mpsc::channel();
        // Two ways to expose the tools: the stdio server (the `--mcp` flag, or
        // the "start with the GUI" setting so an AI client that launches
        // PinSight can call them without a flag) and the loopback HTTP endpoint.
        let mcp_stdio = mcp_mode || config.mcp_enabled;
        let mcp_requests = mcp::new_counter();
        // Repaint hook: an MCP request that arrives while the window is idle
        // must be picked up straight away, or it sits in the channel until the
        // next unrelated repaint and the client times out.
        let mcp_wake: mcp::Wake = {
            let ctx = cc.egui_ctx.clone();
            std::sync::Arc::new(move || ctx.request_repaint())
        };
        let wake_for_call = Some(mcp_wake.clone());
        let mcp_handle = if mcp_stdio {
            Some(mcp::start(
                ui_tx.clone(),
                config.save_dir.clone(),
                mcp_requests.clone(),
                wake_for_call.clone(),
            ))
        } else {
            None
        };
        let (mcp_http, mcp_http_error) = if config.mcp_http_enabled {
            match mcp::start_http(
                ui_tx.clone(),
                config.save_dir.clone(),
                config.mcp_http_port,
                mcp_requests.clone(),
                false,
                wake_for_call,
            ) {
                Ok(http) => (Some(http), None),
                Err(err) => (None, Some(err.to_string())),
            }
        } else {
            (None, None)
        };
        // The UI command channel stays alive for the whole session even when
        // no MCP transport is running: the settings page can start one later
        // without a restart, and polling an empty channel costs nothing.
        let (pin_tx, pin_rx) = std::sync::mpsc::channel();

        let settings_tab = config.settings_tab;
        let mut app = Self {
            hotkey_draft: config.hotkeys.clone(),
            recording_app_key: None,
            controls_sub: ControlsSub::Global,
            pins_sub: PinsSub::Display,
            started: std::time::Instant::now(),
            #[cfg(windows)]
            startup_trims: 0,
            #[cfg(windows)]
            last_trim: std::time::Instant::now(),
            save_dir_draft: config.save_dir.display().to_string(),
            name_template_draft: config.name_template.clone(),
            auto_daily_draft: config.automation.daily_times.join(", "),
            auto_workflow_draft: config.automation.workflow.join(", "),
            font_path_draft: config
                .font_path
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_default(),
            active_group: config.pin_groups.first().map(|g| g.id).unwrap_or(1),
            config,
            hotkeys,
            tr,
            mcp_handle,
            mcp_http,
            mcp_http_error,
            mcp_requests,
            mcp_wake,
            mcp_stdio_just_stopped: false,
            ai_test_rx: None,
            ai_test_result: None,
            action_more_open: false,
            ui_rx: Some(ui_rx),
            ui_tx,
            capture: None,
            pins: Vec::new(),
            pin_tx,
            pin_rx,
            upload_rx: None,
            batch_upload_rx: None,
            gif_editor: GifEditorState::default(),
            gif_rx: None,
            voice_rx: None,
            pdf_rx: None,
            auto_last_fire: std::time::Instant::now(),
            auto_last_sample: std::time::Instant::now(),
            auto_prev_frame: None,
            auto_count: 0,
            auto_rx: None,
            auto_cancel: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            next_pin_id: 1,
            root_restore: None,
            pins_hidden_for_capture: Vec::new(),
            pending_area: None,
            pending_parked: false,
            pending_park_at: None,
            window_picker: None,
            history_scan: None,
            history_selection: Default::default(),
            history_delete_armed: false,
            history_clear_armed: false,
            history_rename: None,
            history_search: HistorySearch {
                query: String::new(),
                index: crate::ocr_text::OcrSearch::new(),
            },
            focus_history_search: false,
            history_focus: None,
            last_window_size: None,
            pending_mcp: None,
            long_job: None,
            record_job: None,
            hud_exclude_frames: 0,
            update_state: UpdateUi::Idle,
            update_check_rx: None,
            update_report: None,
            update_dl: None,
            update_startup_checked: false,
            config_move: None,
            mark_layer: None,
            trim_dialog: None,
            last_video: None,
            toast: None,
            last_image: None,
            history: Vec::new(),
            closed_pins: std::collections::VecDeque::new(),
            picker: None,
            font_families: None,
            group_rename: None,
            last_saved: None,
            ffmpeg: record_ffmpeg(),
            page: Page::Capture,
            textures: HashMap::new(),
            hist_texture_order: VecDeque::new(),
            font_report,
            last_capture_at: None,
            last_region: None,
            background: None,
            // Taskbar icon queued by `apply_window_icon`: egui's
            // ViewportCommand::Icon only reaches the SMALL (title-bar) icon,
            // so the BIG (taskbar) pixels are drained in `ui()`. Outer Some =
            // an update is pending; inner None = fall back to the embedded
            // colour icon.
            pending_taskbar_icon: None,
            // Held for the app's lifetime; dropped just before a restart
            // spawns the fresh process so the new instance can take the slot
            // instead of seeing this (dying) one as "already running".
            instance_guard,
            settings_tab,
            recording_hotkey: None,
            tray_rx: None,
            quitting: false,
            qr_gen_open: false,
            qr_gen_text: String::new(),
            qr_gen_src: String::new(),
            qr_gen_img: None,
            qr_gen_tex: None,
            tray: None,
            tray_sig: (Vec::new(), false, true, true, Vec::new()),
        };

        app.install_tray(&cc.egui_ctx);
        app.apply_window_icon(&cc.egui_ctx);
        app.sync_background(&cc.egui_ctx);
        // The trash is a few-minutes safety net, not a second gallery: drop
        // anything that has been sitting there for over a week so the folder
        // cannot grow without bound.
        let pruned = crate::trash::prune(&crate::trash::dir(), crate::trash::PRUNE_AGE);
        if pruned > 0 {
            tracing::info!(pruned, "pruned stale entries from the capture trash");
        }
        // Bring back the pins that were on screen when the app last exited.
        app.restore_pins_on_launch();

        if app.hotkeys.failures.is_empty() {
            app.toast(app.tr.tr.ready, false);
        } else {
            let msg = app.hotkey_failure_message();
            app.toast(msg, true);
        }

        // Surface a corrupt-config reset so the user knows their settings were
        // dropped and where the bad file was preserved. This overwrites the
        // hotkey toast above (both are rare; the reset is the more urgent one).
        if let Some(path) = config_reset {
            let msg = app
                .tr
                .tr
                .cfg_reset
                .replace("{path}", &path.display().to_string());
            app.toast(msg, true);
        }
        app
    }

    /// Human readable summary of the shortcuts that could not be registered,
    /// e.g. `Shortcut unavailable: Ctrl+Shift+A — already used by another app`.
    fn hotkey_failure_message(&self) -> String {
        let t = self.tr.tr;
        let Some((action, kind)) = self.hotkeys.failures.first().copied() else {
            return t.ready.to_string();
        };
        let combo = self.config.hotkeys.for_action(action);
        let reason = match kind {
            BindingError::InUse => t.hotkey_in_use,
            BindingError::Invalid => t.hotkey_invalid,
            BindingError::Backend => t.hotkey_warning,
        };
        let extra = self.hotkeys.failures.len().saturating_sub(1);
        if extra > 0 {
            format!("{}: {combo} — {reason} (+{extra})", t.hotkey_unavailable)
        } else {
            format!("{}: {combo} — {reason}", t.hotkey_unavailable)
        }
    }

    // ---- plumbing ---------------------------------------------------------

    fn busy_with_capture(&self) -> bool {
        // A capture/selection overlay, a pending (delayed) capture, an in-flight
        // MCP capture, an active recording, or an active long-capture session.
        // Every entry point that *starts* a new capture/record/longshot consults
        // this, so a second session can never be layered on top of one that is
        // already running — which would otherwise leave a frozen-screen overlay
        // fighting an active recording, or two encoders writing at once.
        self.capture.is_some()
            || self.pending_area.is_some()
            || self.pending_mcp.is_some()
            || self.record_job.is_some()
            || self.long_job.is_some()
    }

    /// True when a capture/record/longshot session must NOT be started because
    /// the user is busy with one of our own UI surfaces. Global hotkeys are
    /// registered at the OS level (`global-hotkey` → `RegisterHotKey`) and
    /// consume the keystroke, so without this guard pressing a capture shortcut
    /// while typing in Settings both swallows the character and pops a
    /// fullscreen overlay over the app; and the trim / config-move modal must
    /// not let a second capture session layer on top of it.
    fn capture_blocked_by_ui(&self, ctx: &egui::Context) -> bool {
        if self.trim_dialog.is_some() || self.config_move.is_some() {
            return true;
        }
        // A hotkey recorder is open: the user is pressing the combination they
        // want to bind, so the OS-level hotkey must not fire on it (Ctrl+Shift+F
        // would start a full-screen capture and swallow the very keypress the
        // recorder is waiting for). Same for the in-app key recorder.
        if recorder_owns_input(
            self.recording_hotkey.is_some(),
            self.recording_app_key.is_some(),
        ) {
            return true;
        }
        // Our own window is focused AND one of its widgets (a text field, a
        // button, …) holds focus: starting a desktop-wide capture overlay here
        // would hijack the screen, and the global hotkey has already eaten the
        // keypress. The `raw.focused` gate keeps the capture working when the
        // window is *not* focused — e.g. the user clicked the tray — even though
        // egui may still remember a previously focused widget after a blur.
        let window_focused = ctx.input(|i| i.raw.focused);
        let widget_focused = ctx.memory(|m| m.focused().is_some());
        window_focused && widget_focused
    }

    fn toast(&mut self, text: impl Into<String>, error: bool) {
        self.toast = Some(Toast {
            text: text.into(),
            error,
            at: Instant::now(),
            undo: None,
        });
    }

    /// A toast that also offers "Undo" for a destructive action. `error` only
    /// changes the colour/symbol: a partial failure (some files moved, some
    /// did not) still has to carry the Undo, or the files that *did* move
    /// would be unreachable.
    fn toast_undoable(&mut self, text: impl Into<String>, undo: ToastUndo, error: bool) {
        self.toast = Some(Toast {
            text: text.into(),
            error,
            at: Instant::now(),
            undo: Some(undo),
        });
    }

    fn park_root(&mut self, ctx: &egui::Context) {
        if self.root_restore.is_some() {
            return;
        }
        self.root_restore = ctx.input(|i| i.viewport().outer_rect.map(|r| r.min));
        ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(egui::pos2(
            -10_000.0, -10_000.0,
        )));
        ctx.request_repaint();
    }

    fn restore_root(&mut self, ctx: &egui::Context) {
        if let Some(pos) = self.root_restore.take() {
            ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(pos));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            ctx.request_repaint();
            // The capture overlay is gone; drop the cold font/glyph pages it
            // faulted in so an idle tray process stays lean.
            crate::util::trim_working_set();
        }
    }

    // ---- colour dialog ----------------------------------------------------

    fn open_color_picker(&mut self, target: crate::picker::ColorTarget) {
        use crate::picker::ColorTarget;
        let rgb = match target {
            ColorTarget::Accent => self.config.accent_custom,
            ColorTarget::CaptureMask => self.config.capture_mask_color,
            ColorTarget::CaptureAnchor => self.config.capture_anchor_color,
            ColorTarget::PinShadow => self.config.pin_shadow_color,
            ColorTarget::PinTextBg => self.config.pin_text_bg,
            ColorTarget::PinTextFg => self.config.pin_text_fg,
            ColorTarget::DecoBorder => self
                .config
                .decorations
                .border
                .as_ref()
                .map(|b| [b.color[0], b.color[1], b.color[2]])
                .unwrap_or([255, 255, 255]),
            ColorTarget::DecoShadow => self
                .config
                .decorations
                .shadow
                .as_ref()
                .map(|s| s.color)
                .unwrap_or([0, 0, 0]),
            ColorTarget::CursorHighlight => self.config.cursor_highlight_color,
            ColorTarget::CursorClick => self.config.cursor_click_color,
        };
        self.picker = Some(crate::picker::ColorPicker::new(
            target,
            rgb,
            self.config.custom_colors.clone(),
        ));
    }

    fn apply_picked_color(
        &mut self,
        target: crate::picker::ColorTarget,
        color: egui::Color32,
        ctx: &egui::Context,
    ) {
        use crate::picker::ColorTarget;
        let rgb = [color.r(), color.g(), color.b()];
        match target {
            ColorTarget::Accent => {
                self.config.accent = theme::Accent::Custom;
                self.config.accent_custom = rgb;
                self.apply_theme(ctx);
            }
            ColorTarget::CaptureMask => self.config.capture_mask_color = rgb,
            ColorTarget::CaptureAnchor => self.config.capture_anchor_color = rgb,
            ColorTarget::PinShadow => self.config.pin_shadow_color = rgb,
            ColorTarget::PinTextBg => self.config.pin_text_bg = rgb,
            ColorTarget::PinTextFg => self.config.pin_text_fg = rgb,
            ColorTarget::DecoBorder => {
                if let Some(b) = &mut self.config.decorations.border {
                    b.color = [rgb[0], rgb[1], rgb[2], b.color[3]];
                }
            }
            ColorTarget::DecoShadow => {
                if let Some(s) = &mut self.config.decorations.shadow {
                    s.color = rgb;
                }
            }
            ColorTarget::CursorHighlight => self.config.cursor_highlight_color = rgb,
            ColorTarget::CursorClick => self.config.cursor_click_color = rgb,
        }
        let _ = self.config.save();
    }

    /// Modal list of capturable top-level windows. Picking one captures it and
    /// copies it to the clipboard (the same result as a full-screen copy).
    fn show_window_picker(&mut self, ctx: &egui::Context, p: &Palette) {
        let Some(windows) = self.window_picker.clone() else {
            return;
        };
        let t = self.tr.tr;
        let mut close = false;
        let mut picked: Option<u32> = None;
        egui::Window::new(t.window_picker_title)
            .collapsible(false)
            .resizable(true)
            .default_width(440.0)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .show(ctx, |ui| {
                if windows.is_empty() {
                    ui.label(t.window_picker_empty);
                }
                egui::ScrollArea::vertical()
                    .max_height(360.0)
                    .show(ui, |ui| {
                        for w in &windows {
                            let title = if w.title.trim().is_empty() {
                                w.app.clone()
                            } else {
                                w.title.clone()
                            };
                            let label = format!("{}  —  {}×{}", title, w.rect.w, w.rect.h);
                            if ui.selectable_label(false, label).clicked() {
                                picked = Some(w.id);
                                close = true;
                            }
                        }
                    });
                ui.add_space(8.0);
                if ui::primary_button(ui, p, t.key_cancel).clicked() {
                    close = true;
                }
            });
        if let Some(id) = picked {
            self.capture_window_now(id);
        }
        if close {
            self.window_picker = None;
        }
    }

    /// Floating QR-code generator window (tray → "QR generator"). The preview
    /// is regenerated whenever the text changes; copy / save / pin act on the
    /// rendered image.
    fn show_qr_generator(&mut self, ctx: &egui::Context, p: &Palette) {
        if !self.qr_gen_open {
            return;
        }
        let t = self.tr.tr;
        let mut close = false;
        let mut action: Option<crate::qr::GenAction> = None;
        egui::Window::new(t.qr_gen_title)
            .collapsible(false)
            .resizable(false)
            .default_width(360.0)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .show(ctx, |ui| {
                ui.label(t.qr_gen_hint);
                ui.add_space(6.0);
                if ui
                    .add(
                        egui::TextEdit::multiline(&mut self.qr_gen_text)
                            .hint_text(t.qr_gen_input)
                            .desired_rows(3),
                    )
                    .changed()
                {
                    // Generation is milliseconds for sane payloads, so doing it
                    // inline on the UI thread keeps the code simple.
                    self.qr_gen_src = self.qr_gen_text.clone();
                    self.qr_gen_img = if self.qr_gen_text.trim().is_empty() {
                        None
                    } else {
                        crate::qr::generate(&self.qr_gen_text, 8).ok().map(Arc::new)
                    };
                    // Invalidate the cached texture with the image.
                    self.qr_gen_tex = None;
                }
                // Upload only when the rendered image changed. Doing this on
                // every frame would allocate and free a GPU texture 60x/s.
                if self.qr_gen_tex.is_none() {
                    if let Some(img) = &self.qr_gen_img {
                        let color = egui::ColorImage::from_rgba_unmultiplied(
                            [img.width() as usize, img.height() as usize],
                            img.as_raw(),
                        );
                        // NEAREST so each module stays a crisp square.
                        self.qr_gen_tex = Some(ctx.load_texture(
                            "pinsight-qr-preview",
                            color,
                            egui::TextureOptions::NEAREST,
                        ));
                    }
                }
                if let Some(tex) = &self.qr_gen_tex {
                    let (rect, _) =
                        ui.allocate_exact_size(egui::vec2(224.0, 224.0), egui::Sense::hover());
                    ui.painter().image(
                        tex.id(),
                        rect,
                        egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                        egui::Color32::WHITE,
                    );
                } else if !self.qr_gen_text.trim().is_empty() && self.qr_gen_img.is_none() {
                    ui.label(t.qr_gen_error);
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if let Some(img) = &self.qr_gen_img {
                        if ui::primary_button(ui, p, t.qr_gen_copy).clicked() {
                            action = Some(crate::qr::GenAction::Copy(img.clone()));
                        }
                        if ui.button(t.key_save).clicked() {
                            action = Some(crate::qr::GenAction::Save(img.clone()));
                        }
                        if ui.button(t.ov_pin).clicked() {
                            action = Some(crate::qr::GenAction::Pin(img.clone()));
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button(t.key_cancel).clicked() {
                            close = true;
                        }
                    });
                });
            });
        match action {
            Some(crate::qr::GenAction::Copy(img)) => match crate::clipboard::copy_image(&img) {
                Ok(()) => self.toast(t.copied, false),
                Err(err) => self.toast(format!("{}: {err}", t.clipboard_error), true),
            },
            Some(crate::qr::GenAction::Save(img)) => {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("PNG", &["png"])
                    .set_file_name("qrcode.png")
                    .save_file()
                {
                    match img.save(&path) {
                        Ok(()) => self.toast(t.saved, false),
                        Err(err) => self.toast(format!("{}: {err}", t.save_failed), true),
                    }
                }
            }
            Some(crate::qr::GenAction::Pin(img)) => {
                self.add_pin(img.as_ref().clone(), None);
                self.toast(t.pinned, false);
            }
            None => {}
        }
        if close {
            self.qr_gen_open = false;
        }
    }

    /// Post-recording trim dialog. Two sliders pick the `[start, end)` window;
    /// the actual ffmpeg/GIF work happens on a worker thread and the receiver
    /// is polled here every frame.
    fn show_trim_dialog(&mut self, ctx: &egui::Context, p: &Palette) {
        let t = self.tr.tr;
        // Collect a finished job before drawing, so the dialog closes on the
        // same frame the output is ready.
        let mut finished: Option<Result<PathBuf, String>> = None;
        if let Some(d) = &self.trim_dialog {
            if let Some(rx) = &d.busy {
                match rx.try_recv() {
                    Ok(res) => finished = Some(res),
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        finished = Some(Err("trim thread crashed".into()))
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => {}
                }
            }
        }
        if let Some(res) = finished {
            self.trim_dialog = None;
            match res {
                Ok(path) => {
                    self.last_saved = Some(path.clone());
                    self.toast(format!("{}: {}", t.trim_done, path.display()), false);
                }
                Err(err) => self.toast(format!("{}: {err}", t.trim_failed), true),
            }
            return;
        }

        // Snapshot into locals: the window closure borrows `self` mutably, so
        // it cannot also read other dialog fields for slider ranges.
        let Some((path, duration, mut start, mut end, busy)) = self
            .trim_dialog
            .as_ref()
            .map(|d| (d.path.clone(), d.duration, d.start, d.end, d.busy.is_some()))
        else {
            return;
        };
        let mut apply = false;
        let mut skip = false;
        let mut open = true;
        egui::Window::new(t.trim_title)
            .collapsible(false)
            .resizable(false)
            .default_width(380.0)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .open(&mut open)
            .show(ctx, |ui| {
                ui.label(
                    egui::RichText::new(path.file_name().unwrap_or_default().to_string_lossy())
                        .strong()
                        .color(p.text),
                );
                ui.add_space(4.0);
                ui.label(egui::RichText::new(t.trim_hint).small().color(p.text_weak));
                ui.add_space(8.0);
                ui.label(
                    egui::RichText::new(format!("{:.1} s · {:.1}–{:.1} s", duration, start, end))
                        .monospace()
                        .color(p.text_weak),
                );
                ui.add_enabled_ui(!busy, |ui| {
                    ui.add(
                        egui::Slider::new(&mut start, 0.0..=duration)
                            .text(t.trim_start)
                            .show_value(true),
                    );
                    ui.add(
                        egui::Slider::new(&mut end, 0.0..=duration)
                            .text(t.trim_end)
                            .show_value(true),
                    );
                });
                // Keep a small, non-empty window whichever slider was dragged.
                start = start.clamp(0.0, (duration - 0.2).max(0.0));
                end = end.clamp((start + 0.2).min(duration), duration);
                start = start.min(end - 0.2);
                ui.add_space(6.0);
                ui.label(format!("{} {:.1} s", t.trim_keep, end - start));
                ui.add_space(8.0);
                if busy {
                    ui.label(t.trim_running);
                }
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(!busy, egui::Button::new(t.trim_apply))
                        .clicked()
                    {
                        apply = true;
                    }
                    if ui::link_button(ui, p, ui::Icon::Close, t.trim_skip).clicked() {
                        skip = true;
                    }
                });
            });
        if !open {
            skip = true;
        }
        if skip {
            self.trim_dialog = None;
            return;
        }
        // Write the (possibly clamped) slider values back.
        if let Some(d) = self.trim_dialog.as_mut() {
            d.start = start;
            d.end = end;
        }
        if apply {
            if let Err(err) = crate::trim::validate(start, end, duration) {
                self.toast(format!("{}: {err}", t.trim_failed), true);
                return;
            }
            let fps = self.config.record_fps.clamp(1, 60);
            let src = path.clone();
            let (tx, rx) = std::sync::mpsc::channel();
            let spawned = std::thread::Builder::new()
                .name("pinsight-trim".into())
                .spawn(move || {
                    let res = crate::trim::trim(&src, start, end, fps);
                    let _ = tx.send(res);
                });
            match spawned {
                Ok(_) => {
                    if let Some(d) = self.trim_dialog.as_mut() {
                        d.busy = Some(rx);
                    }
                }
                Err(err) => self.toast(format!("{}: {err}", t.trim_failed), true),
            }
        }
    }

    fn capture_window_now(&mut self, id: u32) {
        match crate::window_shadow::grab(
            id,
            self.config.window_shadow,
            self.config.window_shadow_padding,
        ) {
            Ok(image) => {
                let image = Arc::new(image);
                match copy_to_clipboard(&self.config, &image) {
                    Ok(()) => {
                        if self.config.clipboard_mode != config::ClipboardMode::Disabled {
                            self.toast(self.tr.tr.copied, false);
                        }
                    }
                    Err(err) => self.toast(format!("{}: {err}", self.tr.tr.clipboard_error), true),
                }
                self.last_capture_at = Some(Instant::now());
                self.last_image = Some(image);
            }
            Err(err) => self.toast(format!("{}: {err}", self.tr.tr.capture_failed), true),
        }
    }

    /// Draw the colour dialog and act on what it decided.
    fn show_color_picker(&mut self, ctx: &egui::Context, p: &Palette) {
        let Some(mut picker) = self.picker.take() else {
            return;
        };
        let action = picker.show(ctx, p, self.tr.tr);
        match action {
            None => self.picker = Some(picker),
            Some(crate::picker::PickerAction::Cancel) => {
                self.config.custom_colors = picker.custom.clone();
                let _ = self.config.save();
            }
            Some(crate::picker::PickerAction::PickScreen) => {
                self.config.custom_colors = picker.custom.clone();
                self.picker = Some(picker);
                self.begin_area(Intent::PickColor, ctx);
            }
            Some(crate::picker::PickerAction::Apply(color)) => {
                self.config.custom_colors = picker.custom.clone();
                self.apply_picked_color(picker.target, color, ctx);
            }
        }
    }

    /// Floating status pills for the background jobs, plus the recording
    /// annotation layer.
    ///
    /// These live in their own always-on-top viewports rather than inside the
    /// main window: while a job runs the main window is parked off-screen so it
    /// cannot bleed into the captured pixels — which would also hide anything
    /// drawn in it. A separate window keeps the status visible where the user
    /// is looking, and its buttons are the answer to "how do I stop this?".
    fn show_job_huds(&mut self, ctx: &egui::Context, p: &Palette) {
        let toast = self
            .toast
            .as_ref()
            .map(|t| t.text.clone())
            .unwrap_or_default();

        // Keep both floating HUD pills out of the Windows.Graphics.Capture
        // pipeline. `SetWindowDisplayAffinity(WDA_EXCLUDEFROMCAPTURE)` makes the
        // windows render as transparent to WGC while staying fully visible and
        // interactive on screen — so neither pill is ever baked into a
        // screenshot, GIF or recorded frame, and there is no hide/show flicker.
        // The call is idempotent, so re-applying it every frame is harmless and
        // also re-covers a pill whose window was recreated.
        // Re-assert the WGC exclusion for the first ~1 s of a job, so a pill
        // window created on the first frame is covered, then stop. Doing this
        // every frame made the pill jitter and the hovered cursor flicker;
        // a deferred viewport keeps the same HWND, so the affinity persists.
        let any_job = self.record_job.is_some() || self.long_job.is_some();
        if any_job {
            if self.hud_exclude_frames < 30 {
                crate::capture::set_capture_exclusion(crate::hud::RECORD_WINDOW_TITLE);
                crate::capture::set_capture_exclusion(crate::hud::LONG_WINDOW_TITLE);
                self.hud_exclude_frames += 1;
            }
        } else {
            self.hud_exclude_frames = 0;
        }
        // The annotation toolbar must stay out of the WGC capture, or it would
        // be baked into the recording as a solid card. Unlike the HUD pill (a
        // deferred viewport with a stable HWND that keeps its display affinity),
        // the toolbar is an immediate viewport whose exclusion is therefore
        // re-asserted every frame it is open rather than relying on a one-time
        // attribute that may not survive window recreation. The canvas window is
        // deliberately left visible to WGC — that is how the marks reach the
        // video.
        if self.mark_layer.is_some() && self.record_job.is_some() {
            crate::capture::set_capture_exclusion(crate::marklayer::TOOLBAR_TITLE);
        }

        if let Some(job) = self.record_job.as_mut() {
            match crate::hud::show_record(ctx, job, self.tr.tr, p, Some(toast.as_str())) {
                Some(crate::hud::RecordHudAction::Pause) => job.pause(),
                Some(crate::hud::RecordHudAction::Resume) => job.resume(),
                Some(crate::hud::RecordHudAction::Stop) => {
                    job.stop();
                    self.toast(self.tr.tr.stopping_recording, false);
                }
                Some(crate::hud::RecordHudAction::Annotate) => self.open_mark_layer(ctx),
                None => {}
            }
        } else {
            // No job: retire the deferred HUD viewport and any annotation layer
            // left over from a recording that ended another way (limit reached,
            // tray, MCP).
            crate::hud::close_record(ctx);
            if self.mark_layer.is_some() {
                crate::marklayer::close(ctx);
                self.mark_layer = None;
            }
        }

        if let Some(job) = self.long_job.as_ref() {
            // The pill is excluded from WGC via display affinity (see above), so
            // it is simply shown every frame; no hide/show juggling is needed.
            if crate::hud::show_long(ctx, job, self.tr.tr, p, Some(toast.as_str())) {
                job.stop();
                self.toast(self.tr.tr.long_cancelled, false);
            }
        }

        if let Some(layer) = self.mark_layer.as_mut() {
            let outcome = layer.show(ctx);
            if outcome.cleared {
                self.toast(self.tr.tr.mk_cleared, false);
            }
            if outcome.close {
                crate::marklayer::close(ctx);
                self.mark_layer = None;
            }
        }
    }

    /// Open the annotation layer over the region currently being recorded.
    fn open_mark_layer(&mut self, ctx: &egui::Context) {
        let Some(job) = self.record_job.as_ref() else {
            return;
        };
        if self.mark_layer.is_some() {
            return;
        }
        let theme = match self.config.theme {
            ThemeMode::Light => egui::Theme::Light,
            ThemeMode::Dark => egui::Theme::Dark,
            ThemeMode::System => ctx.theme(),
        };
        self.mark_layer = Some(crate::marklayer::MarkLayer::new(
            job.region,
            job.monitor,
            job.scale,
            self.tr.tr,
            Palette::for_theme(theme, self.config.accent, self.config.accent_custom),
        ));
    }

    /// Arm a capture: honour the configured delay, then let `process_pending`
    /// park the window and grab. Parking happens there (not here) so a delayed
    /// capture keeps the window — and its countdown toast — visible until the
    /// countdown ends.
    fn start_pending(&mut self, job: AreaJob, ctx: &egui::Context) {
        let delay = self.config.capture_delay_secs.min(30) as u64;
        self.pending_parked = false;
        self.pending_park_at = None;
        self.pending_area = Some(PendingArea {
            job,
            at: Instant::now() + Duration::from_secs(delay),
        });
        if delay > 0 {
            self.toast(format!("{} {}", delay, self.tr.tr.cap_delay_unit), false);
        }
        ctx.request_repaint_after(Duration::from_millis(40));
    }

    fn begin_area(&mut self, intent: Intent, ctx: &egui::Context) {
        if self.busy_with_capture() {
            self.toast(self.tr.tr.capture_in_progress, true);
            return;
        }
        // Full-screen / window recording capture immediately: there is no region
        // to draw, so skip the overlay and start the encoder straight away.
        // Region mode still opens the familiar selection overlay.
        if intent == Intent::Record && self.config.record_mode != config::RecordMode::Region {
            self.start_direct_record(ctx);
            return;
        }
        self.start_pending(AreaJob::Overlay(intent), ctx);
    }

    /// Start a screen or window recording without the region-selection overlay.
    /// Used by [`config::RecordMode::Screen`] and [`config::RecordMode::Window`].
    fn start_direct_record(&mut self, ctx: &egui::Context) {
        if self.busy_with_capture() {
            self.toast(self.tr.tr.capture_in_progress, true);
            return;
        }
        if self.record_job.is_some() {
            self.toast(self.tr.tr.already_recording, true);
            return;
        }
        let (monitor_id, relative) = match self.config.record_mode {
            config::RecordMode::Region => unreachable!("region mode uses the overlay"),
            config::RecordMode::Screen => match capture::monitor_at_cursor() {
                Ok(monitor) => (
                    monitor.id,
                    ImgRect::from_min_size(0.0, 0.0, monitor.rect.w as f32, monitor.rect.h as f32),
                ),
                Err(err) => {
                    self.toast(format!("{}", err), true);
                    return;
                }
            },
            config::RecordMode::Window => match capture::foreground_window() {
                Some(win) => {
                    let cx = win.rect.x + win.rect.w as i32 / 2;
                    let cy = win.rect.y + win.rect.h as i32 / 2;
                    match capture::monitor_at(cx, cy) {
                        Ok(monitor) => {
                            let rel = ImgRect::from_min_size(
                                (win.rect.x - monitor.rect.x) as f32,
                                (win.rect.y - monitor.rect.y) as f32,
                                win.rect.w as f32,
                                win.rect.h as f32,
                            )
                            .clamped(monitor.rect.w, monitor.rect.h);
                            (monitor.id, rel)
                        }
                        Err(err) => {
                            self.toast(format!("{}", err), true);
                            return;
                        }
                    }
                }
                None => {
                    self.toast(self.tr.tr.rec_no_window, true);
                    return;
                }
            },
        };
        self.park_root(ctx);
        self.warn_if_hdr_monitor(monitor_id);
        let job = record::start(
            monitor_id,
            relative,
            &self.config.save_dir,
            &self.save_options(),
            self.config.record_max_seconds,
            self.record_options(),
        );
        let path = job.path.clone();
        self.record_job = Some(job);
        self.toast(
            format!("{}: {}", self.tr.tr.act_record_title, path.display()),
            false,
        );
        ctx.request_repaint_after(Duration::from_millis(200));
    }

    fn begin_full_copy(&mut self, ctx: &egui::Context) {
        if self.busy_with_capture() {
            self.toast(self.tr.tr.capture_in_progress, true);
            return;
        }
        self.start_pending(AreaJob::FullCopy, ctx);
    }

    /// Re-grab the last overlay selection and apply `action` to the frame.
    /// Falls back to a normal region capture when nothing has been selected
    /// yet (then only copy makes sense, which the fallback does anyway).
    fn repeat_capture(&mut self, action: RepeatAction, ctx: &egui::Context) {
        if self.busy_with_capture() {
            self.toast(self.tr.tr.capture_in_progress, true);
            return;
        }
        if self.last_region.is_some() {
            self.start_pending(AreaJob::Repeat(action), ctx);
        } else {
            self.begin_area(Intent::Copy, ctx);
        }
    }

    fn process_pending(&mut self, ctx: &egui::Context) {
        const PARK_DELAY: Duration = Duration::from_millis(140);

        // Phase 1: honour the configured delay (0 s = immediately).  The window
        // stays visible during the countdown so the toast can be read.
        if let Some(pending) = self.pending_area.as_ref() {
            if Instant::now() < pending.at {
                ctx.request_repaint_after(Duration::from_millis(100));
                return;
            }
        }
        // Phase 2: park the main window, then let DWM drop it from the desktop
        // frame before grabbing, so it cannot appear in the capture.
        if self.pending_area.is_some() && !self.pending_parked {
            self.park_root(ctx);
            self.pending_parked = true;
            self.pending_park_at = Some(Instant::now());
            ctx.request_repaint_after(Duration::from_millis(40));
            return;
        }
        if self.pending_area.is_some()
            && self
                .pending_park_at
                .map(|t| t.elapsed() < PARK_DELAY)
                .unwrap_or(false)
        {
            ctx.request_repaint_after(Duration::from_millis(40));
            return;
        }
        if let Some(pending) = self.pending_area.take() {
            match pending.job {
                AreaJob::Overlay(intent) => {
                    let pointer = self.config.capture_pointer;
                    if let Ok(monitor) = capture::monitor_at_cursor() {
                        if crate::hdr::is_hdr(&monitor.rect) {
                            self.toast(self.tr.tr.hdr_toast, false);
                        }
                    }
                    let result = capture::monitor_at_cursor().and_then(|monitor| {
                        let mut image = capture::grab_monitor(&monitor)?;
                        if pointer {
                            capture::composite_cursor(&mut image, (monitor.rect.x, monitor.rect.y));
                        }
                        if self.config.show_cursor_effects {
                            capture::composite_cursor_effects(
                                &mut image,
                                (monitor.rect.x, monitor.rect.y),
                                self.config.cursor_highlight_color,
                                self.config.cursor_ring_radius,
                            );
                        }
                        Ok((monitor, image))
                    });
                    self.restore_root(ctx);
                    match result {
                        Ok((monitor, image)) => {
                            let mut session = CaptureSession::new(
                                monitor,
                                image,
                                intent,
                                self.tr.tr,
                                // Follow the *configured* theme, not the
                                // overlay viewport's default: the overlay is
                                // its own viewport and would otherwise stay
                                // dark while the app runs in light mode.
                                match self.config.theme {
                                    ThemeMode::Light => Palette::for_theme(
                                        egui::Theme::Light,
                                        self.config.accent,
                                        self.config.accent_custom,
                                    ),
                                    ThemeMode::Dark => Palette::for_theme(
                                        egui::Theme::Dark,
                                        self.config.accent,
                                        self.config.accent_custom,
                                    ),
                                    ThemeMode::System => Palette::for_theme(
                                        ctx.theme(),
                                        self.config.accent,
                                        self.config.accent_custom,
                                    ),
                                },
                            );
                            // Apply the settings-page preferences to this run.
                            session.prefs = crate::overlay::OverlayPrefs {
                                border_width: self.config.capture_border_width,
                                mask_alpha: self.config.capture_mask_alpha,
                                mask_color: self.config.capture_mask_color,
                                anchors: self.config.capture_anchors,
                                anchor_color: self.config.capture_anchor_color,
                                crosshair: self.config.capture_crosshair,
                                hints: self.config.capture_hints,
                                esc_confirm: self.config.capture_esc_confirm,
                                double_click: self.config.capture_double_click,
                                middle_click: self.config.capture_middle_click,
                                keys: self.config.app_keys.clone(),
                                magnifier: self.config.capture_magnifier,
                                magnifier_size: self.config.capture_magnifier_size,
                                color_format: self.config.color_format,
                                translate: self.config.translate.clone(),
                                translate_proxy: crate::update::proxy_url(&self.config),
                                ocr_export_dir: self.config.save_dir.clone(),
                                upload_enabled: self.config.upload.enabled,
                                ai: self.config.ai.clone(),
                                ai_proxy: crate::update::proxy_url(&self.config),
                            };
                            self.capture = Some(session);
                        }
                        Err(err) => {
                            tracing::warn!(%err, "overlay capture failed");
                            self.toast(format!("{}: {err}", self.tr.tr.capture_failed), true)
                        }
                    }
                }
                AreaJob::FullCopy => {
                    let pointer = self.config.capture_pointer;
                    let result = capture::grab_full_screen().map(|(monitor, mut image)| {
                        if pointer {
                            capture::composite_cursor(&mut image, (monitor.rect.x, monitor.rect.y));
                        }
                        if self.config.show_cursor_effects {
                            capture::composite_cursor_effects(
                                &mut image,
                                (monitor.rect.x, monitor.rect.y),
                                self.config.cursor_highlight_color,
                                self.config.cursor_ring_radius,
                            );
                        }
                        (monitor, image)
                    });
                    self.restore_root(ctx);
                    match result {
                        Ok((_monitor, image)) => {
                            let image = Arc::new(image);
                            match copy_to_clipboard(&self.config, &image) {
                                Ok(()) => {
                                    if self.config.clipboard_mode != config::ClipboardMode::Disabled
                                    {
                                        self.toast(self.tr.tr.copied, false);
                                    }
                                }
                                Err(err) => self
                                    .toast(format!("{}: {err}", self.tr.tr.clipboard_error), true),
                            }
                            self.last_capture_at = Some(Instant::now());
                            self.last_image = Some(image);
                        }
                        Err(err) => {
                            self.toast(format!("{}: {err}", self.tr.tr.capture_failed), true)
                        }
                    }
                }
                AreaJob::Repeat(action) => {
                    let Some((monitor_id, rect)) = self.last_region else {
                        self.restore_root(ctx);
                        return;
                    };
                    let pointer = self.config.capture_pointer;
                    let result = capture::find_monitor(monitor_id)
                        .and_then(|_| capture::grab_physical_rect(rect))
                        .map(|mut image| {
                            if pointer {
                                capture::composite_cursor(&mut image, (rect.x, rect.y));
                            }
                            if self.config.show_cursor_effects {
                                capture::composite_cursor_effects(
                                    &mut image,
                                    (rect.x, rect.y),
                                    self.config.cursor_highlight_color,
                                    self.config.cursor_ring_radius,
                                );
                            }
                            image
                        });
                    self.restore_root(ctx);
                    match result {
                        Ok(image) => {
                            self.last_capture_at = Some(Instant::now());
                            self.last_image = Some(Arc::new(image.clone()));
                            match action {
                                RepeatAction::Copy => {
                                    let image = Arc::new(image);
                                    match copy_to_clipboard(&self.config, &image) {
                                        Ok(()) => {
                                            if self.config.clipboard_mode
                                                != config::ClipboardMode::Disabled
                                            {
                                                self.toast(self.tr.tr.copied, false);
                                            }
                                        }
                                        Err(err) => self.toast(
                                            format!("{}: {err}", self.tr.tr.clipboard_error),
                                            true,
                                        ),
                                    }
                                }
                                RepeatAction::Save => match util::save_image(
                                    &image,
                                    &self.config.save_dir,
                                    &self.save_options(),
                                ) {
                                    Ok(path) => {
                                        self.last_saved = Some(path.clone());
                                        if self.config.capture_sound_save {
                                            util::play_notification(
                                                self.config.sound_file.as_deref(),
                                            );
                                        }
                                        self.toast(
                                            format!("{}: {}", self.tr.tr.saved, path.display()),
                                            false,
                                        );
                                    }
                                    Err(err) => self
                                        .toast(format!("{}: {err}", self.tr.tr.save_failed), true),
                                },
                                RepeatAction::Pin => {
                                    self.add_pin(image, None);
                                    self.toast(self.tr.tr.clipboard_pinned, false);
                                }
                            }
                        }
                        Err(err) => {
                            self.toast(format!("{}: {err}", self.tr.tr.capture_failed), true)
                        }
                    }
                }
                AreaJob::Control => {
                    let level = self.config.control_snap_level;
                    let Some((cx, cy)) = crate::snap::cursor_pos() else {
                        self.restore_root(ctx);
                        self.toast(self.tr.tr.capture_failed, true);
                        return;
                    };
                    let Some(rect) = crate::snap::control_rect_at((cx, cy), level) else {
                        self.restore_root(ctx);
                        self.toast(self.tr.tr.control_not_found, true);
                        return;
                    };
                    let result = capture::grab_physical_rect(rect).map(|mut image| {
                        if self.config.capture_pointer {
                            capture::composite_cursor(&mut image, (rect.x, rect.y));
                        }
                        if self.config.show_cursor_effects {
                            capture::composite_cursor_effects(
                                &mut image,
                                (rect.x, rect.y),
                                self.config.cursor_highlight_color,
                                self.config.cursor_ring_radius,
                            );
                        }
                        image
                    });
                    self.restore_root(ctx);
                    match result {
                        Ok(image) => {
                            // The editor needs a monitor to size/position its
                            // viewport. Build a synthetic one whose rectangle is
                            // exactly the control so the viewport is 1:1 with the
                            // grab and pinning lands it back where it was.
                            let monitor = capture::monitor_at(cx, cy)
                                .ok()
                                .or_else(|| capture::monitor_at_cursor().ok());
                            let (id, name, primary) = match monitor {
                                Some(m) => (m.id, m.name.clone(), m.primary),
                                None => (0u32, String::new(), false),
                            };
                            let synthetic = crate::capture::MonitorInfo {
                                id,
                                name,
                                rect,
                                scale: 1.0,
                                primary,
                            };
                            let tr = self.tr.tr;
                            let palette = match self.config.theme {
                                ThemeMode::Light => Palette::for_theme(
                                    egui::Theme::Light,
                                    self.config.accent,
                                    self.config.accent_custom,
                                ),
                                ThemeMode::Dark => Palette::for_theme(
                                    egui::Theme::Dark,
                                    self.config.accent,
                                    self.config.accent_custom,
                                ),
                                ThemeMode::System => Palette::for_theme(
                                    ctx.theme(),
                                    self.config.accent,
                                    self.config.accent_custom,
                                ),
                            };
                            let mut session =
                                CaptureSession::new(synthetic, image, Intent::Copy, tr, palette);
                            session.prefs = crate::overlay::OverlayPrefs {
                                border_width: self.config.capture_border_width,
                                mask_alpha: self.config.capture_mask_alpha,
                                mask_color: self.config.capture_mask_color,
                                anchors: self.config.capture_anchors,
                                anchor_color: self.config.capture_anchor_color,
                                crosshair: self.config.capture_crosshair,
                                hints: self.config.capture_hints,
                                esc_confirm: self.config.capture_esc_confirm,
                                double_click: self.config.capture_double_click,
                                middle_click: self.config.capture_middle_click,
                                keys: self.config.app_keys.clone(),
                                magnifier: self.config.capture_magnifier,
                                magnifier_size: self.config.capture_magnifier_size,
                                color_format: self.config.color_format,
                                translate: self.config.translate.clone(),
                                translate_proxy: crate::update::proxy_url(&self.config),
                                ocr_export_dir: self.config.save_dir.clone(),
                                upload_enabled: self.config.upload.enabled,
                                ai: self.config.ai.clone(),
                                ai_proxy: crate::update::proxy_url(&self.config),
                            };
                            // Skip the selection phase: the detected control rect
                            // is already the region, so the editor opens straight
                            // on the capture.
                            session.selection = Some(crate::annotate::ImgRect::from_min_size(
                                0.0,
                                0.0,
                                session.image.width() as f32,
                                session.image.height() as f32,
                            ));
                            self.capture = Some(session);
                        }
                        Err(err) => {
                            self.toast(format!("{}: {err}", self.tr.tr.capture_failed), true)
                        }
                    }
                }
                AreaJob::Selection(sel) => {
                    let result = capture::grab_physical_rect(sel.rect).map(|mut image| {
                        if self.config.capture_pointer {
                            capture::composite_cursor(&mut image, (sel.rect.x, sel.rect.y));
                        }
                        if self.config.show_cursor_effects {
                            capture::composite_cursor_effects(
                                &mut image,
                                (sel.rect.x, sel.rect.y),
                                self.config.cursor_highlight_color,
                                self.config.cursor_ring_radius,
                            );
                        }
                        image
                    });
                    self.restore_root(ctx);
                    match result {
                        Ok(image) => {
                            let monitor = capture::monitor_at(
                                sel.rect.x + sel.rect.w as i32 / 2,
                                sel.rect.y + sel.rect.h as i32 / 2,
                            )
                            .ok()
                            .or_else(|| capture::monitor_at_cursor().ok());
                            let (id, name, primary) = match monitor {
                                Some(m) => (m.id, m.name.clone(), m.primary),
                                None => (0u32, String::new(), false),
                            };
                            let synthetic = crate::capture::MonitorInfo {
                                id,
                                name,
                                rect: sel.rect,
                                scale: 1.0,
                                primary,
                            };
                            let palette = match self.config.theme {
                                ThemeMode::Light => Palette::for_theme(
                                    egui::Theme::Light,
                                    self.config.accent,
                                    self.config.accent_custom,
                                ),
                                ThemeMode::Dark => Palette::for_theme(
                                    egui::Theme::Dark,
                                    self.config.accent,
                                    self.config.accent_custom,
                                ),
                                ThemeMode::System => Palette::for_theme(
                                    ctx.theme(),
                                    self.config.accent,
                                    self.config.accent_custom,
                                ),
                            };
                            let mut session = CaptureSession::new(
                                synthetic,
                                image,
                                Intent::Copy,
                                self.tr.tr,
                                palette,
                            );
                            session.prefs = crate::overlay::OverlayPrefs {
                                border_width: self.config.capture_border_width,
                                mask_alpha: self.config.capture_mask_alpha,
                                mask_color: self.config.capture_mask_color,
                                anchors: self.config.capture_anchors,
                                anchor_color: self.config.capture_anchor_color,
                                crosshair: self.config.capture_crosshair,
                                hints: self.config.capture_hints,
                                esc_confirm: self.config.capture_esc_confirm,
                                double_click: self.config.capture_double_click,
                                middle_click: self.config.capture_middle_click,
                                keys: self.config.app_keys.clone(),
                                magnifier: self.config.capture_magnifier,
                                magnifier_size: self.config.capture_magnifier_size,
                                color_format: self.config.color_format,
                                translate: self.config.translate.clone(),
                                translate_proxy: crate::update::proxy_url(&self.config),
                                ocr_export_dir: self.config.save_dir.clone(),
                                upload_enabled: self.config.upload.enabled,
                                ai: self.config.ai.clone(),
                                ai_proxy: crate::update::proxy_url(&self.config),
                            };
                            session.selection = Some(crate::annotate::ImgRect::from_min_size(
                                0.0,
                                0.0,
                                session.image.width() as f32,
                                session.image.height() as f32,
                            ));
                            self.capture = Some(session);
                        }
                        Err(err) => {
                            self.toast(format!("{}: {err}", self.tr.tr.capture_failed), true)
                        }
                    }
                }
            }
        }

        if let Some(pending) = &self.pending_mcp {
            if pending.at.elapsed() < PARK_DELAY {
                ctx.request_repaint_after(Duration::from_millis(40));
                return;
            }
            let Some(pending) = self.pending_mcp.take() else {
                return;
            };

            let captured = (|| -> Result<(RgbaImage, Option<PathBuf>), String> {
                let image = if let Some(rect) = pending.region {
                    capture::grab_physical_rect(rect).map_err(|e| e.to_string())?
                } else {
                    let monitor = match pending.monitor_id {
                        Some(id) => capture::find_monitor(id).map_err(|e| e.to_string())?,
                        None => capture::monitor_at_cursor().map_err(|e| e.to_string())?,
                    };
                    capture::grab_monitor(&monitor).map_err(|e| e.to_string())?
                };
                let path = if pending.save {
                    Some(
                        util::save_image(&image, &self.config.save_dir, &self.save_options())
                            .map_err(|e| e.to_string())?,
                    )
                } else {
                    None
                };
                Ok((image, path))
            })();

            // Bring back the pins we hid for a clean MCP screenshot, in the
            // exact visibility state they had before the grab.
            for (id, was_visible) in self.pins_hidden_for_capture.drain(..) {
                if let Some(pin) = self.pins.iter_mut().find(|pin| pin.id == id) {
                    pin.set_visible(was_visible);
                }
            }
            self.restore_root(ctx);
            match captured {
                Ok((image, path)) => {
                    let base64 = if pending.return_base64 {
                        encode_png_base64(&image).ok()
                    } else {
                        None
                    };
                    let width = image.width();
                    let height = image.height();
                    self.last_image = Some(Arc::new(image));
                    self.last_capture_at = Some(Instant::now());
                    if let Some(path) = &path {
                        self.last_saved = Some(path.clone());
                    }
                    let _ = pending.reply.send(Ok(CapturedImage {
                        path,
                        width,
                        height,
                        base64,
                    }));
                }
                Err(err) => {
                    let _ = pending.reply.send(Err(err.clone()));
                    self.toast(format!("{}: {err}", self.tr.tr.capture_failed), true);
                }
            }
        }
    }

    fn process_ui_commands(&mut self, ctx: &egui::Context) {
        let Some(rx) = self.ui_rx.take() else { return };
        let commands: Vec<UiCommand> = rx.try_iter().collect();
        self.ui_rx = Some(rx);
        for command in commands {
            self.handle_ui_command(command, ctx);
        }
    }

    fn handle_ui_command(&mut self, command: UiCommand, ctx: &egui::Context) {
        match command {
            UiCommand::Capture {
                monitor_id,
                region,
                save,
                return_base64,
                reply,
            } => {
                if self.busy_with_capture() {
                    let _ = reply.send(Err("a capture is already in progress".into()));
                    return;
                }
                // MCP screenshots should contain only the screen content, not
                // our own pinboard. Hide every currently visible pin before
                // the grab and remember its previous state; `finish_capture`
                // restores it. Invisible pins (hidden group / global toggle)
                // stay invisible.
                self.pins_hidden_for_capture = crate::pin::capture_hidden_snapshot(
                    &self
                        .pins
                        .iter()
                        .map(|pin| (pin.id, pin.is_visible()))
                        .collect::<Vec<_>>(),
                );
                for pin in &mut self.pins {
                    if pin.is_visible() {
                        pin.set_visible(false);
                    }
                }
                self.park_root(ctx);
                self.pending_mcp = Some(PendingMcpCapture {
                    monitor_id,
                    region,
                    save,
                    return_base64,
                    reply,
                    at: Instant::now(),
                });
                ctx.request_repaint_after(Duration::from_millis(40));
            }
            UiCommand::Pin {
                path,
                base64,
                reply,
            } => {
                let result = load_image(path.as_deref(), base64.as_deref())
                    .map(|image| self.add_pin(image, None))
                    .map_err(|e| e.to_string());
                let _ = reply.send(result);
            }
            UiCommand::ListPins { reply } => {
                let pins = self
                    .pins
                    .iter()
                    .map(|pin| PinSummary {
                        id: pin.id,
                        width: pin.image.width(),
                        height: pin.image.height(),
                        x: pin.x as f32,
                        y: pin.y as f32,
                    })
                    .collect();
                let _ = reply.send(Ok(pins));
            }
            UiCommand::ClosePin { id, reply } => {
                let existed = self.pins.iter().any(|pin| pin.id == id);
                if let Some(pin) = self.pins.iter_mut().find(|pin| pin.id == id) {
                    pin.close();
                }
                self.pins.retain(|pin| pin.id != id);
                self.textures.remove(&format!("pin-{id}"));
                let _ = reply.send(if existed {
                    Ok(())
                } else {
                    Err(format!("no pin with id {id}"))
                });
            }
            UiCommand::StartRecording {
                monitor_id,
                region,
                fps,
                reply,
            } => {
                if self.record_job.is_some() {
                    let _ = reply.send(Err("already recording".into()));
                    return;
                }
                let monitor = match monitor_id {
                    Some(id) => capture::find_monitor(id).map_err(|e| e.to_string()),
                    None => capture::monitor_at_cursor().map_err(|e| e.to_string()),
                };
                let monitor = match monitor {
                    Ok(monitor) => monitor,
                    Err(err) => {
                        let _ = reply.send(Err(err));
                        return;
                    }
                };
                let relative = match region {
                    Some(rect) => ImgRect::from_min_size(
                        (rect.x - monitor.rect.x) as f32,
                        (rect.y - monitor.rect.y) as f32,
                        rect.w as f32,
                        rect.h as f32,
                    )
                    .clamped(monitor.rect.w, monitor.rect.h),
                    None => ImgRect::from_min_size(
                        0.0,
                        0.0,
                        monitor.rect.w as f32,
                        monitor.rect.h as f32,
                    ),
                };
                if self.busy_with_capture() {
                    let _ = reply.send(Err("a capture is in progress".into()));
                    return;
                }
                self.park_root(ctx);
                // The settings own fps, but an explicit MCP/CLI request wins so
                // automation can pick a rate per job.
                let mut ropts = self.record_options();
                if fps > 0 {
                    ropts.fps = fps.clamp(4, 60);
                }
                let job = record::start(
                    monitor.id,
                    relative,
                    &self.config.save_dir,
                    &self.save_options(),
                    self.config.record_max_seconds,
                    ropts,
                );
                let path = job.path.display().to_string();
                self.record_job = Some(job);
                let _ = reply.send(Ok(path));
            }
            UiCommand::StopRecording { reply } => match &self.record_job {
                Some(job) => {
                    job.stop();
                    let _ = reply.send(Ok(job.path.display().to_string()));
                    self.toast(self.tr.tr.stopping_recording, false);
                }
                None => {
                    let _ = reply.send(Err("not recording".into()));
                }
            },
            UiCommand::AiConfig { reply } => {
                let _ = reply.send(Ok((
                    self.config.ai.clone(),
                    crate::update::proxy_url(&self.config),
                )));
            }
            UiCommand::Status { reply } => {
                let status = StatusInfo {
                    version: env!("CARGO_PKG_VERSION").to_string(),
                    pins: self.pins.len(),
                    recording: self.record_job.is_some(),
                    save_dir: self.config.save_dir.display().to_string(),
                    mcp_requests: self.mcp_requests.load(std::sync::atomic::Ordering::Relaxed),
                };
                let _ = reply.send(Ok(status));
            }
        }
    }

    fn poll_jobs(&mut self, ctx: &egui::Context) {
        if self.ai_test_rx.is_some() {
            let outcome = self
                .ai_test_rx
                .as_ref()
                .map(|rx| rx.try_recv())
                .unwrap_or(Err(std::sync::mpsc::TryRecvError::Disconnected));
            match outcome {
                Ok(Ok(_)) => {
                    self.ai_test_result = Some((true, self.tr.tr.ai_test_ok.to_string()));
                    self.ai_test_rx = None;
                }
                Ok(Err(err)) => {
                    self.ai_test_result = Some((false, crate::ai::ai_error_text(&err, self.tr.tr)));
                    self.ai_test_rx = None;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.ai_test_result = Some((false, self.tr.tr.ai_err_response.to_string()));
                    self.ai_test_rx = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(120));
                }
            }
        }
        if let Some(mut job) = self.long_job.take() {
            match job.poll() {
                Some(LongShotUpdate::Finished { image, truncated }) => {
                    self.restore_root(ctx);
                    match longshot::save(&image, &self.config.save_dir, &self.save_options()) {
                        Ok(path) => {
                            self.last_saved = Some(path.clone());
                            self.last_capture_at = Some(Instant::now());
                            // A long screenshot is usually far taller than the
                            // screen, so a pin would render it as an unreadable
                            // thin strip. Open the saved file in the default
                            // viewer instead, where the full image can be
                            // scrolled and zoomed.
                            util::open_path(&path);
                            // A capture that hit the frame/height cap is only a
                            // *prefix* of the page. Say so in the same toast
                            // (toasts are single-slot, so a second one would
                            // overwrite the saved path) and give it the warning
                            // colour instead of reporting it as complete.
                            let text = if truncated {
                                format!(
                                    "{}: {} · {}",
                                    self.tr.tr.long_saved,
                                    path.display(),
                                    self.tr.tr.long_truncated,
                                )
                            } else {
                                format!("{}: {}", self.tr.tr.long_saved, path.display())
                            };
                            self.toast(text, truncated);
                        }
                        Err(err) => self.toast(format!("{}: {err}", self.tr.tr.save_failed), true),
                    }
                }
                Some(LongShotUpdate::Failed(err)) => {
                    self.restore_root(ctx);
                    self.toast(format!("{}: {err}", self.tr.tr.long_failed), true)
                }
                Some(LongShotUpdate::Progress { frames, height }) => {
                    // Live feedback during the multi-second auto-scroll: each
                    // tick refreshes the toast (resetting its lifetime) so the
                    // progress stays on screen until the capture finishes,
                    // instead of the plain "started" toast expiring at 6s.
                    self.toast(
                        format!(
                            "{} · {} {} · {}px",
                            self.tr.tr.long_progress, frames, self.tr.tr.frames, height
                        ),
                        false,
                    );
                    self.long_job = Some(job);
                }
                None => {
                    self.long_job = Some(job);
                }
            }
            ctx.request_repaint_after(Duration::from_millis(200));
        }

        if let Some(mut job) = self.record_job.take() {
            match job.poll() {
                Some(RecordUpdate::Finished {
                    path,
                    frames,
                    truncated,
                }) => {
                    self.restore_root(ctx);
                    self.last_saved = Some(path.clone());
                    if truncated {
                        // The clip was cut short by a capture failure (monitor
                        // unplugged, device lost, …): keep the partial file but
                        // warn instead of claiming a clean save.
                        self.toast(
                            format!(
                                "{}: {} ({} {})",
                                self.tr.tr.rec_truncated,
                                path.display(),
                                frames,
                                self.tr.tr.frames
                            ),
                            true,
                        );
                    } else {
                        self.toast(
                            format!(
                                "{}: {} ({} {})",
                                self.tr.tr.saved,
                                path.display(),
                                frames,
                                self.tr.tr.frames
                            ),
                            false,
                        );
                    }
                    // Offer a head/tail trim. `frames / fps` is a good enough
                    // duration estimate (the recorder writes one frame per
                    // tick); ffprobe is not required. GIF needs no ffmpeg.
                    let fps = self.config.record_fps.clamp(1, 60) as f64;
                    let duration = frames as f64 / fps;
                    self.last_video = Some((path.clone(), duration));
                    let ext = path
                        .extension()
                        .and_then(|e| e.to_str())
                        .unwrap_or("")
                        .to_ascii_lowercase();
                    let can_trim = (ext == "mp4" && self.ffmpeg) || ext == "gif";
                    if can_trim && duration >= 0.5 {
                        self.trim_dialog = Some(TrimDialog::new(path, duration));
                    }
                }
                Some(RecordUpdate::Failed(err)) => {
                    self.restore_root(ctx);
                    self.toast(format!("{}: {err}", self.tr.tr.save_failed), true)
                }
                Some(RecordUpdate::Cancelled) => {
                    self.restore_root(ctx);
                }
                Some(RecordUpdate::Progress { .. }) => {
                    self.record_job = Some(job);
                    ctx.request_repaint_after(Duration::from_millis(250));
                }
                Some(RecordUpdate::Countdown { .. }) => {
                    self.record_job = Some(job);
                    ctx.request_repaint_after(Duration::from_millis(200));
                }
                None => {
                    self.record_job = Some(job);
                    ctx.request_repaint_after(Duration::from_millis(250));
                }
            }
        }
    }

    /// Kick off a GitHub release check on a worker thread.
    fn begin_update_check(&mut self) {
        if self.update_check_rx.is_some() {
            return;
        }
        self.update_state = UpdateUi::Checking;
        let (tx, rx) = std::sync::mpsc::channel();
        self.update_check_rx = Some(rx);
        let cfg = self.config.clone();
        std::thread::Builder::new()
            .name("pinsight-update-check".into())
            .spawn(move || {
                let _ = tx.send(crate::update::fetch(&cfg));
            })
            .ok();
    }

    /// Drain the update check / download workers and run the startup check.
    fn poll_update(&mut self, ctx: &egui::Context) {
        use std::sync::mpsc::TryRecvError;

        if let Some(rx) = &self.update_check_rx {
            match rx.try_recv() {
                Ok(Ok(report)) => {
                    if let Some(rel) = report.available() {
                        let v = rel.version.clone();
                        self.toast(format!("{} v{v}", self.tr.tr.upd_available_toast), false);
                    }
                    self.update_report = Some(report);
                    self.update_state = UpdateUi::Ready;
                    self.update_check_rx = None;
                }
                Ok(Err(err)) => {
                    self.update_state = UpdateUi::Error(err);
                    self.update_check_rx = None;
                }
                Err(TryRecvError::Disconnected) => {
                    self.update_state = UpdateUi::Error(self.tr.tr.upd_check_failed.to_string());
                    self.update_check_rx = None;
                }
                Err(TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(200));
                }
            }
        }

        if let Some(job) = &self.update_dl {
            match job.rx.try_recv() {
                Ok(Ok(path)) => {
                    self.update_state = UpdateUi::Downloaded(path);
                    self.update_dl = None;
                    self.toast(self.tr.tr.upd_downloaded, false);
                }
                Ok(Err(err)) => {
                    self.update_state = UpdateUi::Error(err);
                    self.update_dl = None;
                }
                Err(TryRecvError::Disconnected) => {
                    self.update_state = UpdateUi::Error(self.tr.tr.upd_download_failed.to_string());
                    self.update_dl = None;
                }
                Err(TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(120));
                }
            }
        }

        // One-shot startup check, a few seconds in so the window is already up.
        if self.config.update_on_start
            && !self.update_startup_checked
            && self.started.elapsed() > Duration::from_secs(4)
        {
            self.update_startup_checked = true;
            self.begin_update_check();
        }
    }

    /// Modal for changing the configuration folder (with an optional migration).
    fn show_config_move_dialog(&mut self, ctx: &egui::Context, p: &Palette) {
        #[derive(Clone, Copy)]
        enum MoveAction {
            Migrate,
            Switch,
            Cancel,
            Restart,
            Later,
        }
        let t = self.tr.tr;
        let (done, dir) = match &self.config_move {
            Some(ConfigMove::Confirm { dir }) => (false, dir.clone()),
            Some(ConfigMove::Done { dir }) => (true, dir.clone()),
            None => return,
        };
        let mut action: Option<MoveAction> = None;
        egui::Window::new(if done {
            t.cfg_move_done_title
        } else {
            t.cfg_move_title
        })
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .show(ctx, |ui| {
            ui.set_max_width(460.0);
            if done {
                ui.label(egui::RichText::new(t.cfg_move_done_body).size(ui::scaled(ui, 12.5)));
            } else {
                ui.label(
                    egui::RichText::new(
                        t.cfg_move_body.replace("{dir}", &dir.display().to_string()),
                    )
                    .size(ui::scaled(ui, 12.5)),
                );
            }
            ui.add_space(6.0);
            ui.label(
                egui::RichText::new(dir.display().to_string())
                    .monospace()
                    .size(ui::scaled(ui, 11.0))
                    .color(p.text_weak),
            );
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if done {
                    if ui::primary_button(ui, p, t.cfg_move_restart).clicked() {
                        action = Some(MoveAction::Restart);
                    }
                    if ui::button(ui, p, t.cfg_move_later).clicked() {
                        action = Some(MoveAction::Later);
                    }
                } else {
                    if ui::primary_button(ui, p, t.cfg_move_migrate).clicked() {
                        action = Some(MoveAction::Migrate);
                    }
                    if ui::button(ui, p, t.cfg_move_switch).clicked() {
                        action = Some(MoveAction::Switch);
                    }
                    if ui::button(ui, p, t.ov_cancel).clicked() {
                        action = Some(MoveAction::Cancel);
                    }
                }
            });
        });

        match action {
            Some(MoveAction::Migrate) | Some(MoveAction::Switch) => {
                let migrate = matches!(action, Some(MoveAction::Migrate));
                // Flush unsaved settings to the current folder so the copy
                // carries the latest values.
                let _ = self.config.save();
                match config::set_custom_dir(&dir, migrate) {
                    Ok(n) => {
                        if migrate {
                            self.toast(t.cfg_move_ok.replace("{n}", &n.to_string()), false);
                        }
                        self.config_move = Some(ConfigMove::Done { dir });
                    }
                    Err(err) => {
                        self.toast(format!("{}: {err}", t.cfg_move_failed), true);
                        self.config_move = None;
                    }
                }
            }
            Some(MoveAction::Cancel) | Some(MoveAction::Later) => {
                self.config_move = None;
            }
            Some(MoveAction::Restart) => {
                self.config_move = None;
                self.restart_app(ctx);
            }
            None => {}
        }
    }

    /// Open an image dropped onto the window in the editor.
    ///
    /// Dragging a screenshot file onto a screenshot tool is the second thing
    /// anyone tries after opening it (Finder, Preview, every browser). The
    /// path was already delivered to us by the OS — we just never looked at
    /// it. Non-image drops are rejected with the reason rather than silently
    /// swallowed, and a drop while another editor session is live is ignored
    /// instead of clobbering it.
    fn handle_dropped_files(&mut self, ctx: &egui::Context) {
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .collect()
        });
        if dropped.is_empty() {
            return;
        }
        if self.capture.is_some() {
            self.toast(self.tr.tr.capture_in_progress, true);
            return;
        }
        // Only the first image: opening several editors at once cannot be
        // represented (there is one overlay session), so the rest are left to
        // the gallery, which lists every file in the folder anyway.
        let image = dropped.iter().find(|path| is_image_file(path));
        match image {
            Some(path) => self.edit_history_file(path, ctx),
            None => self.toast(self.tr.tr.drop_not_image, true),
        }
    }

    /// Keyboard shortcuts that work while PinSight's own window has focus.
    ///
    /// Every other shortcut in this app is a *global* hotkey — it fires from
    /// anywhere on the desktop. Nothing was bound to the main window itself,
    /// so a user who opened it had to reach for the mouse to change page,
    /// which is the first thing anyone tries with `Cmd/Ctrl+1…5`. The
    /// combinations are deliberately `Ctrl/Cmd+<digit>`: that is what every
    /// tabbed app (browsers, Slack, Finder) binds, it cannot collide with a
    /// text field's own editing keys, and it is ignored while a modal owns the
    /// screen or a text field has focus (typing "1" must stay typing "1").
    fn handle_window_keys(&mut self, ctx: &egui::Context) {
        // Only while our window is the one in front. A focused text box does
        // *not* block these: `Ctrl+1…5` / `Ctrl+F` are what browsers and
        // Slack bind, and they keep working with the caret in a field. Typing
        // a bare "1" is unaffected because the modifier is required and the
        // event is consumed before the field sees it.
        // Modals do block: they own the screen, so switching the page behind
        // one would be an edit to something the user cannot see.
        let focused = ctx.input(|i| i.raw.focused);
        if !focused {
            return;
        }
        let modal = self.capture.is_some()
            || self.picker.is_some()
            || self.window_picker.is_some()
            || self.trim_dialog.is_some()
            || self.config_move.is_some()
            || self.history_rename.is_some()
            || self.group_rename.is_some()
            || self.qr_gen_open
            || self.recording_hotkey.is_some()
            || self.recording_app_key.is_some();
        if modal {
            return;
        }
        // `Modifiers::COMMAND` is Ctrl on Windows/Linux and Cmd on macOS —
        // egui maps it for us, so the hint text and the binding agree.
        let pages = [
            (egui::Key::Num1, Page::Capture),
            (egui::Key::Num2, Page::History),
            (egui::Key::Num3, Page::Pins),
            (egui::Key::Num4, Page::Gif),
            (egui::Key::Num5, Page::Settings),
        ];
        let hit = ctx.input_mut(|i| {
            pages
                .iter()
                .find(|(key, _)| consume_command_key(i, *key))
                .map(|(_, page)| *page)
        });
        if let Some(page) = hit {
            self.page = page;
            ctx.request_repaint();
        }
        // Find: jumps to the gallery and puts the caret in the search box.
        if ctx.input_mut(|i| consume_command_key(i, egui::Key::F)) {
            self.page = Page::History;
            self.focus_history_search = true;
            ctx.request_repaint();
        }
    }

    fn handle_hotkeys(&mut self, ctx: &egui::Context) {
        let actions = self.hotkeys.poll();
        if !actions.is_empty() {
            tracing::debug!(?actions, "global hotkey fired");
        }
        // Don't let a capture/record/longshot shortcut fire while the user is
        // typing in our own window or a modal owns the screen (the OS-level
        // hotkey would otherwise both swallow the keystroke and hijack it).
        let blocked = self.capture_blocked_by_ui(ctx);
        for action in actions {
            match action {
                Action::CaptureArea => {
                    if blocked {
                        continue;
                    }
                    self.begin_area(Intent::Copy, ctx)
                }
                Action::CaptureFull => {
                    if blocked {
                        continue;
                    }
                    self.begin_full_copy(ctx)
                }
                Action::PinClipboard => self.pin_clipboard(),
                Action::LongCapture => {
                    if let Some(job) = &self.long_job {
                        job.stop();
                        self.toast(self.tr.tr.long_cancelled, false);
                    } else if self.record_job.is_some() {
                        // A recording is running: the long-capture hotkey
                        // cancels it rather than starting a second session on
                        // top of it.
                        if let Some(job) = &self.record_job {
                            job.stop();
                            self.toast(self.tr.tr.stopping_recording, false);
                        }
                    } else if blocked {
                        // Our window/modal owns the input; not a real request
                        // to start a session.
                    } else {
                        self.begin_area(Intent::LongShot, ctx);
                    }
                }
                Action::Record => {
                    if self.record_job.is_some() {
                        if let Some(job) = &self.record_job {
                            job.stop();
                            self.toast(self.tr.tr.stopping_recording, false);
                        }
                    } else if self.long_job.is_some() {
                        // A long capture is running: the record hotkey cancels
                        // it rather than starting a recording over the scroll.
                        if let Some(job) = &self.long_job {
                            job.stop();
                            self.toast(self.tr.tr.long_cancelled, false);
                        }
                    } else if blocked {
                        // Our window/modal owns the input; not a real request
                        // to start a session.
                    } else {
                        self.begin_area(Intent::Record, ctx);
                    }
                }
                Action::SaveLast => self.save_last(),
                Action::AiLast => {
                    if blocked {
                        continue;
                    }
                    self.ai_last(ctx);
                }
                Action::CaptureSelection => {
                    if blocked {
                        continue;
                    }
                    self.capture_selection(ctx);
                }
                Action::TogglePins => self.toggle_all_pins(),
                Action::RepeatCapture => {
                    if blocked {
                        continue;
                    }
                    self.repeat_capture(RepeatAction::Copy, ctx)
                }
                Action::PickColor => {
                    if blocked {
                        continue;
                    }
                    self.begin_area(Intent::PickColor, ctx)
                }
                Action::CaptureControl => {
                    if blocked {
                        continue;
                    }
                    self.start_pending(AreaJob::Control, ctx)
                }
                Action::ToggleGroup(id) => self.toggle_group(id),
            }
            ctx.request_repaint();
        }
    }

    /// Capture whatever is selected in the frontmost application. Detection
    /// runs off-thread (UIA / AX can block) and is read-only — we never inject
    /// Ctrl+C or touch the user's clipboard. Falls back to the active window,
    /// then to the normal region overlay when nothing is selected.
    fn capture_selection(&mut self, ctx: &egui::Context) {
        if self.busy_with_capture() {
            self.toast(self.tr.tr.capture_in_progress, true);
            return;
        }
        match crate::selection::selection_around_cursor() {
            Some(sel) => {
                tracing::debug!(
                    kind = ?sel.kind,
                    x = sel.rect.x,
                    y = sel.rect.y,
                    w = sel.rect.w,
                    h = sel.rect.h,
                    "selection capture detected"
                );
                self.start_pending(AreaJob::Selection(sel), ctx)
            }
            None => self.begin_area(Intent::Copy, ctx),
        }
    }

    fn pin_clipboard(&mut self) {
        // An image is the common case; text is rendered to an image when the
        // "convert text to an image" option is on.
        if let Ok(image) = clipboard_image() {
            self.add_pin(image, None);
            self.toast(self.tr.tr.clipboard_pinned, false);
            return;
        }
        if self.config.pin_text_to_image {
            if let Some(text) = clipboard_text() {
                // A single existing file path is usually an Explorer copy, not
                // something the user wants pinned as text.
                if self.config.pin_skip_file_paths && looks_like_file_path(&text) {
                    self.toast(self.tr.tr.clipboard_no_image, true);
                    return;
                }
                if let Some(image) = crate::text_font::render_text_image(
                    &text,
                    self.config.pin_text_margin,
                    self.config.pin_text_max_width,
                    self.config.pin_text_font_size,
                    self.config.pin_text_bg,
                    self.config.pin_text_fg,
                ) {
                    self.add_pin(image, None);
                    self.toast(self.tr.tr.clipboard_pinned, false);
                    return;
                }
            }
        }
        self.toast(self.tr.tr.clipboard_no_image, true);
    }

    /// How a capture should be named and encoded, taken from the settings.
    fn save_options(&self) -> util::SaveOptions {
        util::SaveOptions {
            template: self.config.name_template.clone(),
            quality: self.config.image_quality,
            max_kb: (self.config.save_max_kb > 0).then_some(self.config.save_max_kb as usize),
            format: self.config.image_format,
            title: String::new(),
            decorations: self.config.decorations.clone(),
        }
    }

    /// Build the recorder's `RecordOptions` from the current settings. Keeps the
    /// two `record::start` call sites (overlay + tray) in sync.
    fn record_options(&self) -> record::RecordOptions {
        let c = &self.config;
        record::RecordOptions {
            fps: c.record_fps,
            resolution: c.record_resolution.size(),
            webcam: if c.record_webcam {
                Some(c.webcam_device.clone())
            } else {
                None
            },
            system_audio: if c.record_system_audio {
                Some(c.system_audio_device.clone())
            } else {
                None
            },
            mic: if c.record_mic {
                Some(c.mic_device.clone())
            } else {
                None
            },
            countdown: c.record_countdown,
            cursor_effects: c.show_cursor_effects,
            cursor_highlight_color: c.cursor_highlight_color,
            cursor_click_color: c.cursor_click_color,
            cursor_ring_radius: c.cursor_ring_radius,
            // The watermark is shared with screenshots: one switch covers both.
            watermark: c.decorations.watermark.clone(),
        }
    }

    fn save_last(&mut self) {
        let Some(image) = self.last_image.clone() else {
            self.toast(self.tr.tr.nothing_to_save, true);
            return;
        };
        match util::save_image(&image, &self.config.save_dir, &self.save_options()) {
            Ok(path) => {
                self.last_saved = Some(path.clone());
                if self.config.capture_sound_save {
                    util::play_notification(self.config.sound_file.as_deref());
                }
                self.toast(format!("{}: {}", self.tr.tr.saved, path.display()), false);
            }
            Err(err) => self.toast(format!("{}: {err}", self.tr.tr.save_failed), true),
        }
    }

    /// Ask the vision model about the last capture, straight from the global
    /// hotkey: the AI-era counterpart of `save_last`. Opens the editor on that
    /// capture and starts the analysis there, so the answer lands in the same
    /// panel the AI pill uses.
    fn ai_last(&mut self, ctx: &egui::Context) {
        if !self.config.ai.is_configured() {
            // Say why, and go to the settings slice that fixes it — the same
            // contract as the dimmed Action Bar pills.
            self.toast(self.ai_blocked_reason().to_string(), true);
            self.page = Page::Settings;
            self.config.settings_tab = config::SettingsTab::Ai;
            return;
        }
        if self.last_image.is_none() {
            self.toast(self.tr.tr.nothing_to_save, true);
            return;
        }
        self.edit_last_with(ctx, LastEdit::Ai);
    }

    fn upload_last(&mut self) {
        if self.upload_rx.is_some() {
            self.toast(self.tr.tr.uploading, false);
            return;
        }
        let Some(image) = self.last_image.clone() else {
            self.toast(self.tr.tr.nothing_to_save, true);
            return;
        };
        if !self.config.upload.enabled {
            // Point at the switch instead of failing with a bare error.
            self.toast(self.tr.tr.dis_upload, true);
            self.page = Page::Settings;
            self.config.settings_tab = config::SettingsTab::Output;
            return;
        }
        let mut upload_cfg = self.config.upload.clone();
        if upload_cfg.backend == crate::config::UploadBackend::Local
            && upload_cfg.local.folder.as_os_str().is_empty()
        {
            upload_cfg.local.folder = self.config.save_dir.join("uploaded");
        }
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let result =
                crate::upload::upload_image(&image, &upload_cfg).map_err(|e| e.to_string());
            let _ = tx.send(result);
        });
        self.upload_rx = Some(rx);
        self.toast(self.tr.tr.uploading, false);
    }

    fn copy_last(&mut self) {
        let Some(image) = self.last_image.clone() else {
            self.toast(self.tr.tr.nothing_to_save, true);
            return;
        };
        match crate::clipboard::copy_image(&image) {
            Ok(()) => self.toast(self.tr.tr.copied, false),
            Err(err) => self.toast(format!("{}: {err}", self.tr.tr.copy_failed), true),
        }
    }

    /// Remember a capture in the rolling history.
    ///
    /// The history is capped so a long session cannot grow the resident set
    /// without bound; the oldest entry falls off the end.
    fn push_history(&mut self, image: &Arc<RgbaImage>) {
        // The cap comes from the settings page (1–200, so a typo cannot make
        // the process hold every capture of the session).
        let limit = self.config.capture_history_limit.clamp(1, 200) as usize;
        self.history.insert(0, image.clone());
        self.history.truncate(limit);
    }

    /// Keep a closed pin around so it can be reopened.
    ///
    /// Only the bitmap and geometry are kept: a pin is a window, and the
    /// window is exactly what the user asked to get rid of. `pin_restore_limit`
    /// of 0 turns the whole feature off.
    fn push_closed_pin(&mut self, closed: ClosedPin) {
        let limit = self.config.pin_restore_limit.min(50) as usize;
        if limit == 0 {
            self.closed_pins.clear();
            return;
        }
        self.closed_pins.push_back(closed);
        while self.closed_pins.len() > limit {
            self.closed_pins.pop_front();
        }
    }

    /// Restore pins saved at the previous exit (best effort). Called once
    /// during startup; a missing/corrupt snapshot simply yields no pins.
    fn restore_pins_on_launch(&mut self) {
        if !self.config.restore_pins_on_startup {
            return;
        }
        let limit = self.config.pin_restore_limit as usize;
        if limit == 0 {
            return;
        }
        let entries = crate::pin_restore::load(&self.config.save_dir);
        let max_size = self.config.pin_max_size.max(64);
        for (path, saved) in entries.into_iter().rev().take(limit) {
            let Ok(image) = image::open(&path).map(|img| img.to_rgba8()) else {
                continue;
            };
            let (iw, ih) = image.dimensions();
            if iw == 0 || ih == 0 {
                continue;
            }
            let scale = (max_size as f32 / iw.max(ih) as f32).min(1.0);
            let pw = ((iw as f32 * scale).round() as u32).max(24);
            let ph = ((ih as f32 * scale).round() as u32).max(24);
            let audio = saved
                .audio
                .as_ref()
                .map(PathBuf::from)
                .filter(|p| p.is_file());
            let id = self.next_pin_id;
            self.next_pin_id += 1;
            let group = self.resolve_group(saved.group);
            match Pin::create(
                id,
                Arc::new(image),
                saved.x,
                saved.y,
                pw,
                ph,
                self.tr.tr,
                self.config.pin_opacity,
                self.config.pin_shadow,
                self.config.pin_shadow_color,
                self.config.pin_wheel_zoom,
                self.config.pin_zoom_at_cursor,
                self.config.pin_smooth_zoom,
                self.config.pin_middle_close,
                self.config.pin_gestures.encoded(),
                group,
                audio,
                self.pin_tx.clone(),
            ) {
                Ok(mut pin) => {
                    if self.config.pin_through {
                        pin.toggle_passthrough();
                    }
                    self.pins.push(pin);
                }
                Err(err) => tracing::warn!(%err, "could not restore a pin on launch"),
            }
        }
    }

    /// Bring back the most recently closed pin, at its old position.
    fn restore_closed_pin(&mut self) {
        let Some(closed) = self.closed_pins.pop_back() else {
            self.toast(self.tr.tr.pin_nothing_to_restore, true);
            return;
        };
        let id = self.next_pin_id;
        self.next_pin_id += 1;
        let group = self.resolve_group(closed.group);
        let pin_w = closed.w.max(24);
        let pin_h = closed.h.max(24);
        // The stored image is the original full resolution but `w`/`h` are the
        // on-screen size, so resize to match before recreating (same corruption
        // guard as `add_pin`).
        let image = image::imageops::resize(
            &*closed.image,
            pin_w,
            pin_h,
            image::imageops::FilterType::Triangle,
        );
        match Pin::create(
            id,
            Arc::new(image),
            closed.x,
            closed.y,
            pin_w,
            pin_h,
            self.tr.tr,
            self.config.pin_opacity,
            self.config.pin_shadow,
            self.config.pin_shadow_color,
            self.config.pin_wheel_zoom,
            self.config.pin_zoom_at_cursor,
            self.config.pin_smooth_zoom,
            self.config.pin_middle_close,
            self.config.pin_gestures.encoded(),
            group,
            None,
            self.pin_tx.clone(),
        ) {
            Ok(mut pin) => {
                if self.config.pin_through {
                    pin.toggle_passthrough();
                }
                self.pins.push(pin);
                self.toast(self.tr.tr.pin_restored, false);
            }
            Err(err) => self.toast(format!("{}: {err}", self.tr.tr.pin_create_failed), true),
        }
    }

    /// Collect a finished upload job and report it. On success the shareable
    /// link is copied to the clipboard; on failure an error toast is shown.
    fn poll_upload(&mut self) {
        let Some(rx) = self.upload_rx.as_ref() else {
            return;
        };
        match rx.try_recv() {
            Ok(Ok(url)) => {
                if let Err(err) = crate::clipboard::copy_text(&url) {
                    self.toast(format!("{}: {err}", self.tr.tr.upload_failed), true);
                } else {
                    self.toast(format!("{}: {url}", self.tr.tr.uploaded), false);
                }
                self.upload_rx = None;
            }
            Ok(Err(err)) => {
                self.toast(format!("{}: {err}", self.tr.tr.upload_failed), true);
                self.upload_rx = None;
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.upload_rx = None;
            }
        }
    }

    /// Receive a finished batch gallery upload. All successful links are put
    /// on the clipboard as one newline-separated block.
    fn poll_batch_upload(&mut self) {
        let Some(rx) = self.batch_upload_rx.as_ref() else {
            return;
        };
        match rx.try_recv() {
            Ok(Ok(links)) => {
                self.batch_upload_rx = None;
                if links.is_empty() {
                    return;
                }
                let text = links.join("\n");
                match crate::clipboard::copy_text(&text) {
                    Ok(()) => self.toast(format!("{} {}", self.tr.tr.uploaded, links.len()), false),
                    Err(err) => self.toast(format!("{}: {err}", self.tr.tr.upload_failed), true),
                }
            }
            Ok(Err(err)) => {
                self.toast(format!("{}: {err}", self.tr.tr.upload_failed), true);
                self.batch_upload_rx = None;
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.batch_upload_rx = None;
            }
        }
    }

    /// Receive the result of a background GIF-edit job and surface it as a
    /// status line on the GIF editor page.
    fn poll_gif(&mut self) {
        let Some(rx) = self.gif_rx.as_ref() else {
            return;
        };
        match rx.try_recv() {
            Ok(Ok(path)) => {
                self.gif_editor.status = Some((
                    format!("{}: {}", self.tr.tr.gif_done, path.display()),
                    false,
                ));
                self.gif_rx = None;
            }
            Ok(Err(err)) => {
                self.gif_editor.status = Some((format!("{}: {err}", self.tr.tr.gif_failed), true));
                self.gif_rx = None;
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.gif_rx = None;
            }
        }
    }

    /// Record a voice note from the tray: capture the microphone for the
    /// configured duration into the save folder, off the UI thread.
    fn record_voice_note(&mut self) {
        if !crate::record::ffmpeg_available() {
            self.toast(self.tr.tr.voice_needs_ffmpeg, true);
            return;
        }
        if self.voice_rx.is_some() {
            return;
        }
        let dir = self.config.save_dir.clone();
        let _ = std::fs::create_dir_all(&dir);
        let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
        let out = dir.join(format!("voice-{stamp}.wav"));
        let seconds = self.config.voice_seconds.max(1);
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let res = crate::voice::record(&out, Some(seconds))
                .map(|_| out.clone())
                .map_err(|e| e.to_string());
            let _ = tx.send(res);
        });
        self.voice_rx = Some(rx);
        self.toast(self.tr.tr.voice_recording, false);
    }

    /// Receive a finished voice-note recording and pin it as a voice pin.
    fn poll_voice(&mut self) {
        let Some(rx) = self.voice_rx.as_ref() else {
            return;
        };
        match rx.try_recv() {
            Ok(Ok(path)) => {
                // Render a waveform thumbnail (or a plain accent card if the
                // WAV cannot be parsed) and pin it with the audio attached so
                // the user can double-click to play it back.
                let image =
                    crate::voice::thumbnail(&path).unwrap_or_else(crate::voice::fallback_thumbnail);
                self.add_pin(image, Some(path.clone()));
                self.toast(self.tr.tr.voice_pinned, false);
                self.voice_rx = None;
            }
            Ok(Err(err)) => {
                self.toast(format!("{}: {err}", self.tr.tr.voice_failed), true);
                self.voice_rx = None;
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.voice_rx = None;
            }
        }
    }

    /// Drive unattended captures. All screen grabbing, pixel comparison and
    /// workflow I/O happen on a worker thread; this method only decides *when*
    /// to start a tick and relays the result into a toast. The repaint is
    /// scheduled from the effective cadence so an idle, tray-hidden process
    /// still wakes up on time without polling every frame.
    fn poll_automation(&mut self, ctx: &egui::Context) {
        // If automation was switched off mid-tick, discard the in-flight
        // result instead of popping a "capture done/failed" toast for a run
        // the user already cancelled. Also drop the cached frame.
        if !self.config.automation.enabled {
            if self.auto_rx.take().is_some() {
                tracing::debug!("automation disabled; cancelling in-flight tick");
            }
            // Signal the worker so it stops before any remaining side effects
            // (save / upload) — discarding only the rx still lets those run.
            self.auto_cancel
                .store(true, std::sync::atomic::Ordering::Relaxed);
            self.auto_prev_frame = None;
            return;
        }

        // 1. Harvest a finished tick before considering a new one.
        if let Some(rx) = self.auto_rx.as_ref() {
            match rx.try_recv() {
                Ok(Ok(tick)) => {
                    self.auto_rx = None;
                    self.auto_prev_frame = tick.frame;
                    if tick.fired {
                        self.auto_count = self.auto_count.saturating_add(1);
                        if let Some(report) = tick.report {
                            if report.ok() {
                                self.toast(
                                    format!("{}: {}", self.tr.tr.auto_done, report.summary()),
                                    false,
                                );
                            } else {
                                self.toast(
                                    format!(
                                        "{}: {}",
                                        self.tr.tr.auto_failed,
                                        report.errors.join("; ")
                                    ),
                                    true,
                                );
                            }
                        }
                    }
                }
                Ok(Err(err)) => {
                    self.toast(format!("{}: {err}", self.tr.tr.auto_failed), true);
                    self.auto_rx = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    return; // a tick is still running
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.auto_rx = None;
                }
            }
        }

        let cfg = self.config.automation.clone();
        // (Disabled state already returned at the top of this method.)
        // Never layer an automatic capture over an active overlay/recording.
        if self.busy_with_capture() || self.capture_blocked_by_ui(ctx) {
            return;
        }
        if cfg.max_captures > 0 && self.auto_count >= cfg.max_captures {
            return;
        }

        let now = chrono::Local::now();
        let hms = (now.hour() as u8, now.minute() as u8, now.second() as u8);
        let since_fire = self.auto_last_fire.elapsed();
        let schedule = cfg.schedule();
        let schedule_due = crate::automation::is_due(&schedule, hms, since_fire);
        // Region monitoring samples on its own cadence. It is only consulted
        // when no scheduled capture is due, so a monitored region cannot
        // multiply an already-fixed capture rate.
        let monitor_due = cfg.monitor_enabled
            && !schedule_due
            && self.auto_last_sample.elapsed() >= cfg.monitor_period();

        // Choose the wake-up interval: the nearest of the schedule countdown
        // and the monitor period, capped at 5 s so config changes take effect
        // promptly and a clock/DST jump cannot stall us for a whole day.
        let cadence = if cfg.monitor_enabled {
            cfg.monitor_period()
        } else {
            schedule
                .next_in(hms, since_fire)
                .unwrap_or(Duration::from_secs(5))
        };
        ctx.request_repaint_after(
            cadence
                .min(Duration::from_secs(5))
                .max(Duration::from_millis(200)),
        );

        if !schedule_due && !monitor_due {
            return;
        }

        // Snapshot everything the worker needs; no borrows cross the spawn.
        // A scheduled capture always fires; a monitor sample fires only when
        // the sampled frame differs enough from the previous one.
        let fire_on_change = monitor_due && !schedule_due;
        if schedule_due {
            self.auto_last_fire = Instant::now();
        }
        if monitor_due {
            self.auto_last_sample = Instant::now();
        }
        let prev = self.auto_prev_frame.take();
        let monitor = cfg.monitor_enabled;
        let rect: Option<crate::util::PhysRect> =
            cfg.monitor_rect.map(|[x, y, w, h]| crate::util::PhysRect {
                x,
                y,
                w: w.max(0) as u32,
                h: h.max(0) as u32,
            });
        let threshold = cfg.monitor_threshold;
        let plan = cfg.workflow_plan();
        let mut params = crate::autorun::RunParams::from_config(&self.config);
        if params.upload.backend == crate::config::UploadBackend::Local
            && params.upload.local.folder.as_os_str().is_empty()
        {
            params.upload.local.folder = self.config.save_dir.join("uploaded");
        }

        let (tx, rx) = std::sync::mpsc::channel();
        self.auto_rx = Some(rx);
        // Fresh cancel flag for this tick (clears any prior disable signal).
        self.auto_cancel
            .store(false, std::sync::atomic::Ordering::Relaxed);
        let cancel = self.auto_cancel.clone();
        std::thread::Builder::new()
            .name("pinsight-automation".into())
            .spawn(move || {
                let result = (|| -> Result<crate::autorun::AutoTick, String> {
                    let grab = match rect {
                        Some(r) => capture::grab_physical_rect(r),
                        None => capture::grab_full_screen().map(|(_, img)| img),
                    };
                    let frame = grab.map_err(|e| e.to_string())?;
                    // Monitor mode: compare against the previous sample. The
                    // very first tick only seeds the baseline (never fires), so
                    // enabling the monitor does not immediately dump a capture.
                    let changed = match &prev {
                        Some(p) => crate::automation::region_changed(p, &frame, threshold, 4),
                        None => false,
                    };
                    // A scheduled tick always fires. A monitor-only tick fires
                    // only when the region changed; the first sample seeds the
                    // baseline (`prev == None`) and never produces a capture.
                    let fired = if fire_on_change { changed } else { true };
                    let report = if fired {
                        Some(crate::autorun::execute(
                            &frame,
                            &plan,
                            &params,
                            Some(&cancel),
                        ))
                    } else {
                        None
                    };
                    // Keep the frame only when we are monitoring (needed for
                    // the next comparison); a scheduled capture need not hold
                    // a full-screen buffer between ticks.
                    Ok(crate::autorun::AutoTick {
                        fired,
                        report,
                        frame: if monitor { Some(frame) } else { None },
                    })
                })();
                let _ = tx.send(result);
            })
            .ok();
    }

    /// The GIF editor page: pick a GIF, pick an operation, run it on a worker
    /// thread and report the result on the same page.
    fn gif_page(&mut self, ui: &mut egui::Ui, p: &Palette) {
        let t = self.tr.tr;
        self.page_header(ui, p, t.gif_title, t.gif_subtitle);

        // Same card rhythm as Capture / History: one card per job, labels on
        // the left and controls on the right. The page used to be a bare
        // `egui::Heading` followed by default-styled widgets, which read as a
        // developer form dropped into a finished app.
        egui::ScrollArea::vertical()
            .id_salt("pinsight-gif-scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let mut run = false;
                {
                    let ed = &mut self.gif_editor;

                    ui::card(ui, p, |ui| {
                        ui::section_header(ui, p, Icon::Film, t.gif_input);
                        ui.add_space(8.0);

                        // The path box sits next to the Choose button, in the
                        // order you read it: "which file" → pick it. The card
                        // heading above already says "GIF file"; repeating it
                        // as the row label made the two lines read as a copy
                        // / paste artefact, so this row carries only controls.
                        ui::field_row_h(ui, p, ui::ROW_HEIGHT, "", |ui| {
                            if ui::button(ui, p, t.gif_choose).clicked() {
                                if let Some(path) = rfd::FileDialog::new()
                                    .add_filter("GIF", &["gif"])
                                    .pick_file()
                                {
                                    ed.input = path.to_string_lossy().to_string();
                                    if ed.output.is_empty() {
                                        let mut o = path.clone();
                                        let stem = o
                                            .file_stem()
                                            .unwrap_or_default()
                                            .to_string_lossy()
                                            .to_string();
                                        o.set_file_name(format!("{stem}-out"));
                                        o.set_extension("gif");
                                        ed.output = o.to_string_lossy().to_string();
                                    }
                                }
                            }
                            ui.add(egui::TextEdit::singleline(&mut ed.input).desired_width(240.0));
                        });

                        ui::field_row_h(ui, p, ui::ROW_HEIGHT, t.gif_operation, |ui| {
                            let options = [
                                (0u8, t.gif_op_trim),
                                (1, t.gif_op_crop),
                                (2, t.gif_op_text),
                                (3, t.gif_op_mp4),
                            ];
                            if let Some(op) = ui::segmented(ui, p, ed.op, &options) {
                                ed.op = op;
                            }
                        });

                        ui.add_space(4.0);
                        match ed.op {
                            0 => {
                                ui::field_row(ui, p, t.gif_start_frame, |ui| {
                                    ui.add(
                                        egui::DragValue::new(&mut ed.start).range(0..=1_000_000),
                                    );
                                });
                                ui::field_row(ui, p, t.gif_end_frame, |ui| {
                                    ui.add(egui::DragValue::new(&mut ed.end).range(0..=1_000_000));
                                });
                            }
                            1 => {
                                ui::field_row(ui, p, t.gif_x, |ui| {
                                    ui.add(egui::DragValue::new(&mut ed.x).range(0..=100_000));
                                });
                                ui::field_row(ui, p, t.gif_y, |ui| {
                                    ui.add(egui::DragValue::new(&mut ed.y).range(0..=100_000));
                                });
                                ui::field_row(ui, p, t.gif_w, |ui| {
                                    ui.add(egui::DragValue::new(&mut ed.w).range(0..=100_000));
                                });
                                ui::field_row(ui, p, t.gif_h, |ui| {
                                    ui.add(egui::DragValue::new(&mut ed.h).range(0..=100_000));
                                });
                            }
                            2 => {
                                ui::field_row(ui, p, t.gif_text, |ui| {
                                    ui.add(
                                        egui::TextEdit::singleline(&mut ed.text)
                                            .desired_width(260.0),
                                    );
                                });
                                ui::field_row(ui, p, t.gif_font_size, |ui| {
                                    ui.add(egui::DragValue::new(&mut ed.font_size).range(4..=200));
                                });
                                ui::field_row(ui, p, t.gif_text_pos, |ui| {
                                    let options = [
                                        (0u8, t.gif_pos_tl),
                                        (1, t.gif_pos_tr),
                                        (2, t.gif_pos_bl),
                                        (3, t.gif_pos_br),
                                        (4, t.gif_pos_c),
                                    ];
                                    if let Some(pos) = ui::segmented(ui, p, ed.pos, &options) {
                                        ed.pos = pos;
                                    }
                                });
                            }
                            _ => {
                                ui::hint_row(ui, p, Icon::Info, t.gif_needs_ffmpeg);
                            }
                        }

                        if ed.op != 3 {
                            ui::field_row(ui, p, t.gif_speed, |ui| {
                                let mut value = ed.speed as f32;
                                if ui::slider(ui, p, &mut value, 1.0..=30.0, 0, "").changed() {
                                    ed.speed = value.round() as i32;
                                }
                            });
                        }

                        ui::field_row(ui, p, t.gif_output, |ui| {
                            ui.add(egui::TextEdit::singleline(&mut ed.output).desired_width(260.0));
                        });

                        ui.add_space(10.0);
                        let busy = self.gif_rx.is_some();
                        ui.add_enabled_ui(!busy, |ui| {
                            let label = if busy { t.gif_running } else { t.gif_run };
                            if ui::primary_button(ui, p, label).clicked() {
                                run = true;
                            }
                        });
                        if busy {
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                ui.spinner();
                                ui.label(
                                    egui::RichText::new(t.gif_running)
                                        .size(ui::scaled(ui, 12.0))
                                        .color(p.text_weak),
                                );
                            });
                        }
                    });
                }

                if run {
                    self.start_gif_job();
                }

                if let Some((msg, is_err)) = self.gif_editor.status.clone() {
                    ui.add_space(10.0);
                    ui::card(ui, p, |ui| {
                        let color = if is_err { p.danger } else { p.success };
                        let icon = if is_err { Icon::Close } else { Icon::Check };
                        ui.horizontal(|ui| {
                            let (rect, _) = ui
                                .allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::hover());
                            ui::paint_icon(ui.painter(), rect, icon, color, 2.0);
                            ui.label(
                                egui::RichText::new(msg.clone())
                                    .size(ui::scaled(ui, 12.5))
                                    .color(color),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if !is_err
                                        && ui::link_button(ui, p, Icon::Folder, t.gif_open)
                                            .clicked()
                                    {
                                        let out = PathBuf::from(self.gif_editor.output.trim());
                                        if !out.as_os_str().is_empty() {
                                            crate::util::open_path(&out);
                                        }
                                    }
                                },
                            );
                        });
                    });
                }
            });
    }

    /// Start the GIF edit on a worker thread, then poll it in `poll_gif`.
    fn start_gif_job(&mut self) {
        let t = self.tr.tr;
        let ed = &mut self.gif_editor;
        if ed.input.trim().is_empty() {
            ed.status = Some((t.gif_need_input.to_string(), true));
            return;
        }
        let input = PathBuf::from(ed.input.trim());
        let output = if ed.output.trim().is_empty() {
            let mut o = input.clone();
            let stem = o
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string();
            o.set_file_name(format!("{stem}-out"));
            o.set_extension(if ed.op == 3 { "mp4" } else { "gif" });
            o
        } else {
            let mut o = PathBuf::from(ed.output.trim());
            if ed.op == 3 {
                o.set_extension("mp4");
            }
            o
        };
        if let Some(parent) = output.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let op = ed.op;
        let start = ed.start as usize;
        let end = if ed.end == 0 {
            None
        } else {
            Some(ed.end as usize)
        };
        let (x, y, w, h) = (ed.x, ed.y, ed.w, ed.h);
        let text = ed.text.clone();
        let font_size = ed.font_size;
        let pos = ed.pos;
        let speed = ed.speed;
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let res = (|| -> anyhow::Result<()> {
                match op {
                    0 => crate::gifedit::trim(&input, &output, start, end, speed)?,
                    1 => crate::gifedit::crop(&input, &output, x, y, w, h, speed)?,
                    2 => {
                        let position = match pos {
                            0 => crate::gifedit::TextPos::TopLeft,
                            1 => crate::gifedit::TextPos::TopRight,
                            2 => crate::gifedit::TextPos::BottomLeft,
                            3 => crate::gifedit::TextPos::BottomRight,
                            _ => crate::gifedit::TextPos::Center,
                        };
                        crate::gifedit::add_text(
                            &input,
                            &output,
                            &crate::gifedit::TextOptions {
                                text,
                                font_size,
                                color: [255, 255, 255],
                                position,
                            },
                            speed,
                        )?;
                    }
                    _ => crate::gifedit::to_mp4(&input, &output)?,
                }
                Ok(())
            })();
            let _ = tx.send(res.map(|_| output).map_err(|e| e.to_string()));
        });
        self.gif_rx = Some(rx);
        self.gif_editor.status = None;
    }

    // ---- pin groups ------------------------------------------------------

    /// A group id that still exists, falling back to the first one.
    ///
    /// Pins outlive the group they were created in (a group can be deleted
    /// while its pins are open), so every lookup has to degrade gracefully.
    fn resolve_group(&self, id: u32) -> u32 {
        if self.config.pin_groups.iter().any(|g| g.id == id) {
            id
        } else {
            self.config.pin_groups.first().map(|g| g.id).unwrap_or(1)
        }
    }

    /// Display name of a group, falling back to the translated default.
    fn group_name(&self, id: u32) -> String {
        let t = self.tr.tr;
        self.config
            .pin_groups
            .iter()
            .find(|g| g.id == id)
            .map(|g| {
                if g.name.trim().is_empty() {
                    t.pin_group_default.to_string()
                } else {
                    g.name.clone()
                }
            })
            .unwrap_or_else(|| t.pin_group_default.to_string())
    }

    /// How many pins a group currently holds.
    fn group_count(&self, id: u32) -> usize {
        self.pins.iter().filter(|pin| pin.group == id).count()
    }

    /// Add an empty group and make it the active one.
    fn create_group(&mut self) {
        let next = self
            .config
            .pin_groups
            .iter()
            .map(|g| g.id)
            .max()
            .unwrap_or(0)
            + 1;
        self.config.pin_groups.push(config::PinGroup {
            id: next,
            name: String::new(),
            hidden: false,
            hotkey: String::new(),
        });
        self.active_group = next;
        let _ = self.config.save();
    }

    /// Rename a group; an empty name falls back to the default label.
    fn rename_group(&mut self, id: u32, name: String) {
        if let Some(group) = self.config.pin_groups.iter_mut().find(|g| g.id == id) {
            group.name = name.trim().to_string();
            let _ = self.config.save();
        }
    }

    /// Delete a group. Its pins move to the first remaining group rather than
    /// closing: destroying windows the user did not point at is the kind of
    /// surprise a settings action should never spring.
    fn delete_group(&mut self, id: u32) {
        if self.config.pin_groups.len() <= 1 {
            self.toast(self.tr.tr.pin_group_last, true);
            return;
        }
        let fallback = self
            .config
            .pin_groups
            .iter()
            .find(|g| g.id != id)
            .map(|g| g.id)
            .unwrap_or(1);
        self.config.pin_groups.retain(|g| g.id != id);
        for pin in self.pins.iter_mut().filter(|pin| pin.group == id) {
            pin.group = fallback;
        }
        if self.active_group == id {
            self.active_group = fallback;
        }
        let _ = self.config.save();
    }

    /// Show or hide a whole group.
    fn set_group_hidden(&mut self, id: u32, hidden: bool) {
        if let Some(group) = self.config.pin_groups.iter_mut().find(|g| g.id == id) {
            group.hidden = hidden;
        }
        for pin in self.pins.iter_mut().filter(|pin| pin.group == id) {
            pin.set_visible(!hidden);
        }
        let _ = self.config.save();
    }

    /// Flip one group's visibility (the per-group global hotkey path).
    fn toggle_group(&mut self, id: u32) {
        let id = self.resolve_group(id);
        if !self.config.pin_groups.iter().any(|g| g.id == id) {
            return;
        }
        let hidden = !self
            .config
            .pin_groups
            .iter()
            .find(|g| g.id == id)
            .map(|g| g.hidden)
            .unwrap_or(false);
        self.set_group_hidden(id, hidden);
        let name = self.group_name(id);
        if hidden {
            self.toast(
                format!("{}: {}", self.tr.tr.tray_pins_hidden_toast, name),
                false,
            );
        } else {
            self.toast(
                format!("{}: {}", self.tr.tr.tray_pins_shown_toast, name),
                false,
            );
        }
    }

    /// Move one pin into another group.
    fn set_pin_group(&mut self, pin_id: u64, group: u32) {
        let group = self.resolve_group(group);
        if let Some(pin) = self.pins.iter_mut().find(|pin| pin.id == pin_id) {
            pin.group = group;
            // A pin moved into a hidden group must disappear with it.
            let hidden = self
                .config
                .pin_groups
                .iter()
                .find(|g| g.id == group)
                .map(|g| g.hidden)
                .unwrap_or(false);
            pin.set_visible(!hidden);
        }
    }

    fn add_pin(&mut self, image: RgbaImage, audio: Option<PathBuf>) -> u64 {
        let id = self.next_pin_id;
        self.next_pin_id += 1;

        let monitor = capture::monitor_at_cursor()
            .or_else(|_| capture::monitors().map(|m| m[0].clone()))
            .ok();
        let (pos, size) = if let Some(monitor) = monitor {
            let rect = monitor.rect;
            let max_w = rect.w as f32 * 0.8;
            let max_h = rect.h as f32 * 0.85;
            let scale = (max_w / image.width() as f32)
                .min(max_h / image.height() as f32)
                .min(1.0);
            let size = egui::vec2(image.width() as f32, image.height() as f32) * scale;
            let offset = (self.pins.len() as f32 * 16.0).min(120.0);
            let x = rect.x as f32 + (rect.w as f32 - size.x) * 0.5 + offset;
            let y = rect.y as f32 + (rect.h as f32 - size.y) * 0.5 + offset;
            (egui::pos2(x, y), size)
        } else {
            (
                egui::pos2(200.0, 200.0),
                egui::vec2(image.width() as f32, image.height() as f32)
                    .min(egui::vec2(640.0, 480.0)),
            )
        };

        let pin_w = size.x.round().max(24.0) as u32;
        let pin_h = size.y.round().max(24.0) as u32;
        // `Pin::create` builds its BGRA buffer from the exact pixel dimensions
        // passed in, and that buffer's row stride must match the `width`/`height`
        // the window blits it with. The fit-to-monitor `size` here is the
        // on-screen size, so resize the bitmap to it — otherwise a full-res image
        // paired with a scaled width/height desyncs the stride and yields the
        // white/horizontal-noise corruption (triggered whenever scale < 1).
        let image =
            image::imageops::resize(&image, pin_w, pin_h, image::imageops::FilterType::Triangle);
        match Pin::create(
            id,
            Arc::new(image),
            pos.x.round() as i32,
            pos.y.round() as i32,
            pin_w,
            pin_h,
            self.tr.tr,
            self.config.pin_opacity,
            self.config.pin_shadow,
            self.config.pin_shadow_color,
            self.config.pin_wheel_zoom,
            self.config.pin_zoom_at_cursor,
            self.config.pin_smooth_zoom,
            self.config.pin_middle_close,
            self.config.pin_gestures.encoded(),
            self.active_group,
            audio,
            self.pin_tx.clone(),
        ) {
            Ok(mut pin) => {
                if self.config.pin_through {
                    pin.toggle_passthrough();
                }
                self.pins.push(pin)
            }
            Err(err) => self.toast(format!("{}: {err}", self.tr.tr.pin_create_failed), true),
        }
        id
    }

    fn add_pin_at(
        &mut self,
        image: RgbaImage,
        pos: egui::Pos2,
        size: egui::Vec2,
        audio: Option<PathBuf>,
    ) -> u64 {
        // "Reuse the capture position" off means the pin is centred on the
        // monitor instead of sitting exactly where the region was.
        if !self.config.pin_keep_position {
            return self.add_pin(image, audio);
        }
        let id = self.next_pin_id;
        self.next_pin_id += 1;
        // The settings page owns the cap; keep it inside the monitor as well.
        let cap = self.config.pin_max_size.max(320) as f32;
        let max = egui::vec2(cap.min(1200.0), cap.min(900.0));
        let shrink = (max.x / size.x).min(max.y / size.y).min(1.0);
        let size = size * shrink;
        let pin_w = size.x.round().max(24.0) as u32;
        let pin_h = size.y.round().max(24.0) as u32;
        // Resize the bitmap to the on-screen size so the BGRA stride matches the
        // width/height the pin window blits with (see `add_pin` for the full
        // explanation of why a mismatched full-res image corrupts the pin).
        let image =
            image::imageops::resize(&image, pin_w, pin_h, image::imageops::FilterType::Triangle);
        match Pin::create(
            id,
            Arc::new(image),
            pos.x.round() as i32,
            pos.y.round() as i32,
            pin_w,
            pin_h,
            self.tr.tr,
            self.config.pin_opacity,
            self.config.pin_shadow,
            self.config.pin_shadow_color,
            self.config.pin_wheel_zoom,
            self.config.pin_zoom_at_cursor,
            self.config.pin_smooth_zoom,
            self.config.pin_middle_close,
            self.config.pin_gestures.encoded(),
            self.active_group,
            audio,
            self.pin_tx.clone(),
        ) {
            Ok(mut pin) => {
                if self.config.pin_through {
                    pin.toggle_passthrough();
                }
                self.pins.push(pin)
            }
            Err(err) => self.toast(format!("{}: {err}", self.tr.tr.pin_create_failed), true),
        }
        id
    }

    fn poll_pin_events(&mut self) {
        while let Ok(event) = self.pin_rx.try_recv() {
            match event {
                PinEvent::Close(id) => {
                    // Take the entry out first: `remember_closed_pin` needs
                    // `&mut self`, and the pin is gone either way.
                    if let Some(index) = self.pins.iter().position(|pin| pin.id == id) {
                        let closed = ClosedPin {
                            image: self.pins[index].image.clone(),
                            x: self.pins[index].x,
                            y: self.pins[index].y,
                            w: self.pins[index].width,
                            h: self.pins[index].height,
                            group: self.pins[index].group,
                        };
                        self.push_closed_pin(closed);
                        self.pins.remove(index);
                    }
                    self.pins.retain(|pin| pin.id != id);
                    self.textures.remove(&format!("pin-{id}"));
                }
                PinEvent::CopyText(_id) => {
                    // A pin holds an image, so there is no text to copy; the
                    // gesture is offered for symmetry with the other bindings
                    // and simply reports that.
                    self.toast(self.tr.tr.pin_no_text, true);
                }
                PinEvent::Copy(id) => {
                    if let Some(pin) = self.pins.iter().find(|p| p.id == id) {
                        match crate::clipboard::copy_image(&pin.image) {
                            Ok(()) => self.toast(self.tr.tr.copied, false),
                            Err(err) => {
                                tracing::warn!(%err, "pin image copy to clipboard failed");
                                self.toast(format!("{}: {err}", self.tr.tr.copy_failed), true);
                            }
                        }
                    }
                }
                PinEvent::SaveAs(id) => {
                    if let Some(pin) = self.pins.iter().find(|p| p.id == id) {
                        if let Some(path) = rfd::FileDialog::new()
                            .add_filter("PNG", &["png"])
                            .set_file_name(format!("pinsight-pin-{id}.png"))
                            .save_file()
                        {
                            match util::save_png_to(&pin.image, &path) {
                                Ok(()) => self.toast(self.tr.tr.pin_saved, false),
                                Err(err) => {
                                    self.toast(format!("{}: {err}", self.tr.tr.pin_saved), true)
                                }
                            }
                        }
                    }
                }
                PinEvent::Play(id) => {
                    // A voice-note pin: open the attached audio with the OS
                    // default player. Nothing to do for a bare image pin, but
                    // the event is only ever sent when `audio_path` is set.
                    if let Some(pin) = self.pins.iter().find(|p| p.id == id) {
                        if let Some(path) = pin.audio_path.clone() {
                            crate::util::open_path(&path);
                            self.toast(self.tr.tr.pin_playing, false);
                        }
                    }
                }
            }
        }
    }

    /// Drive every live pin window. On Windows the pins are real native
    /// windows with their own message loop and nothing to do here; on every
    /// other platform the pin is an egui deferred viewport fed from this pass.
    #[cfg(not(windows))]
    fn show_pins(&mut self, ctx: &egui::Context) {
        for pin in self.pins.iter_mut() {
            pin.show_viewport(ctx);
        }
    }

    #[cfg(windows)]
    fn show_pins(&mut self, _ctx: &egui::Context) {}

    /// Make the wallpaper texture match the config: load it the first time,
    /// reload it when the path or the blur radius changed, drop it when the
    /// user clears the setting.
    fn sync_background(&mut self, ctx: &egui::Context) {
        let path = self.config.bg_image.clone();
        let blur = self.config.bg_blur;

        if path.is_none() {
            self.background = None;
            self.textures.remove("pinsight-bg");
            return;
        }

        match &mut self.background {
            Some(bg) => {
                if bg.refresh(path.as_deref(), blur) {
                    self.upload_background(ctx);
                }
            }
            None => {
                let Some(path) = path else { return };
                match Background::load(&path, blur) {
                    Some(bg) => {
                        self.background = Some(bg);
                        self.upload_background(ctx);
                    }
                    None => {
                        // A dead path must not break startup, so the setting is
                        // simply forgotten.
                        self.config.bg_image = None;
                        let _ = self.config.save();
                        self.toast(self.tr.tr.bg_load_failed, true);
                    }
                }
            }
        }
    }

    fn upload_background(&mut self, ctx: &egui::Context) {
        let Some(bg) = &self.background else { return };
        let texture = ctx.load_texture(
            "pinsight-bg",
            bg.color_image(),
            egui::TextureOptions::LINEAR,
        );
        self.textures.insert("pinsight-bg".to_string(), texture);
    }

    /// Paint the wallpaper and its darkening veil behind everything else.
    fn paint_background(&self, ui: &egui::Ui, p: &Palette) {
        let Some(bg) = &self.background else { return };
        let Some(texture) = self.textures.get("pinsight-bg") else {
            return;
        };

        let area = ui.max_rect();
        let dest = background::dest_rect(area, bg.size(), self.config.bg_fit);
        let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
        ui.painter()
            .image(texture.id(), dest, uv, egui::Color32::WHITE);

        let dim = self.config.bg_dim.clamp(0.0, 0.95);
        if dim > 0.002 {
            // Dark mode dims with black, which keeps the wallpaper readable.
            // Light mode used to dim with the near-white panel colour, which
            // washed the image out to nothing. A neutral slate veil calms busy
            // photos for text contrast while leaving the image clearly visible.
            let (base, scale) = if p.dark {
                (egui::Color32::BLACK, 1.0)
            } else {
                (egui::Color32::from_rgb(0x4A, 0x50, 0x5C), 0.75)
            };
            let a = (dim * 255.0 * scale) as u8;
            if a > 2 {
                ui.painter()
                    .rect_filled(area, 0.0, theme::with_alpha(base, a));
            }
        }
    }

    /// True when a wallpaper is loaded and should show through the layout.
    fn has_background(&self) -> bool {
        self.background.is_some() && self.textures.contains_key("pinsight-bg")
    }

    // ---- tray -------------------------------------------------------------

    /// Drop the live tray so the next `install_tray` builds a fresh one. A
    /// no-op on platforms without a tray (the field only exists on Windows).
    #[cfg(windows)]
    fn tray_reset(&mut self) {
        self.tray = None;
    }

    #[cfg(not(windows))]
    fn tray_reset(&mut self) {}

    /// Build the tray menu from the current language and install the icon.
    /// On anything other than Windows this is a no-op: the hotkeys and the
    /// main window still work, which is what matters most.
    fn install_tray(&mut self, ctx: &egui::Context) {
        let (tx, rx) = std::sync::mpsc::channel();
        self.tray_rx = Some(rx);

        #[cfg(windows)]
        {
            let items = self.tray_items();
            let icon = self.tray_icon_pixels();
            self.tray =
                crate::tray::Tray::install_with(tx, items, self.tr.tr.tray_tip.to_string(), icon);
            // Let the tray wake the UI: with `ControlFlow::Wait` an idle app
            // never repaints, so queued commands would otherwise be ignored.
            let wake_ctx = ctx.clone();
            crate::tray::set_wake(std::sync::Arc::new(move || wake_ctx.request_repaint()));
            if self.tray.is_none() {
                self.tray_rx = None;
            }
        }
        #[cfg(not(windows))]
        {
            let items = self.tray_items();
            let icon = self.tray_icon_pixels();
            self.tray =
                crate::tray::Tray::install_with(tx, items, self.tr.tr.tray_tip.to_string(), icon);
            let wake_ctx = ctx.clone();
            crate::tray::set_wake(std::sync::Arc::new(move || wake_ctx.request_repaint()));
            if self.tray.is_none() {
                self.tray_rx = None;
            }
        }
    }

    /// Rebuild the tray rows when the state behind their labels changed.
    ///
    /// The popup is assembled from the stored copy each time it opens, so a
    /// stale copy would show outdated "show/hide" wording or a Pins submenu
    /// that is missing a freshly created pin.
    fn sync_tray_menu(&mut self) {
        let sig = (
            // Include the actual pin ids, not just the count: closing pin #5
            // and creating #8 leaves the count at 1 but the Pins submenu label
            // (which shows `pin.id` and issues FocusPin(id)) would stay stale.
            self.pins.iter().map(|p| p.id).collect::<Vec<_>>(),
            self.config.pin_hidden,
            self.config.hotkeys_enabled,
            self.config.enhanced_tray,
            self.config
                .pin_groups
                .iter()
                .map(|g| (g.id, g.name.clone(), g.hidden))
                .collect(),
        );
        if sig == self.tray_sig {
            return;
        }
        self.tray_sig = sig;
        let items = self.tray_items();
        if let Some(tray) = self.tray.as_ref() {
            tray.set_items(items);
        }
    }

    /// The rows of the tray menu, mirroring Snipaste's layout:
    /// capture actions, pin actions, history, then the app-level entries.
    #[cfg(windows)]
    /// Artwork for the tray icon, or `None` to keep the embedded colour icon.
    ///
    /// The "white" style keeps only the glyph of the app icon: the blue plate
    /// has a luminance of about 122 while the crop marks are pure white, so a
    /// threshold cleanly separates them and the result reads as a normal
    /// monochrome tray icon instead of a solid white square.
    #[cfg(windows)]
    fn tray_icon_pixels(&self) -> Option<(u32, u32, Vec<u8>)> {
        use config::TrayIconStyle;
        const SIZE: u32 = 32;

        fn glyph(bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
            let img = image::load_from_memory(bytes).ok()?.to_rgba8();
            let scaled =
                image::imageops::resize(&img, SIZE, SIZE, image::imageops::FilterType::Lanczos3);
            // Plate polarity: the classic indigo plate is dark and the marks
            // bright, the paper-cut mantis plate is light and the marks dark.
            // Average the luminance of the opaque border ring to tell them
            // apart, then keep whichever side is the *marks* as white.
            let mut sum = 0.0f32;
            let mut n = 0u32;
            for y in 0..SIZE {
                for x in 0..SIZE {
                    let border = x < 3 || y < 3 || x >= SIZE - 3 || y >= SIZE - 3;
                    if !border {
                        continue;
                    }
                    let px = scaled.get_pixel(x, y);
                    if px[3] > 200 {
                        let lum =
                            0.299 * px[0] as f32 + 0.587 * px[1] as f32 + 0.114 * px[2] as f32;
                        sum += lum;
                        n += 1;
                    }
                }
            }
            let light_plate = n > 0 && sum / n as f32 > 150.0;
            let mut out = Vec::with_capacity((SIZE * SIZE * 4) as usize);
            for px in scaled.pixels() {
                let lum = 0.299 * px[0] as f32 + 0.587 * px[1] as f32 + 0.114 * px[2] as f32;
                // Soft edge between the plate and the glyph so the marks keep
                // their anti-aliasing.
                let t = ((lum - 150.0) / 70.0).clamp(0.0, 1.0);
                let t = if light_plate { 1.0 - t } else { t };
                let alpha = (px[3] as f32 * t).round() as u8;
                out.extend_from_slice(&[255, 255, 255, alpha]);
            }
            Some((SIZE, SIZE, out))
        }

        fn custom(path: &std::path::Path) -> Option<(u32, u32, Vec<u8>)> {
            let bytes = std::fs::read(path).ok()?;
            let img = image::load_from_memory(&bytes).ok()?.to_rgba8();
            let scaled =
                image::imageops::resize(&img, SIZE, SIZE, image::imageops::FilterType::Lanczos3);
            Some((SIZE, SIZE, scaled.into_raw()))
        }

        match self.config.tray_icon_style {
            TrayIconStyle::Color => None,
            TrayIconStyle::White => glyph(include_bytes!("../assets/icon_glyph.png")),
            TrayIconStyle::Custom => self
                .config
                .tray_icon_path
                .as_deref()
                .and_then(custom)
                .or_else(|| glyph(include_bytes!("../assets/icon_glyph.png"))),
            TrayIconStyle::Auto => {
                if taskbar_is_dark() {
                    glyph(include_bytes!("../assets/icon_glyph.png"))
                } else {
                    None
                }
            }
        }
    }

    #[cfg(not(windows))]
    fn tray_icon_pixels(&self) -> Option<(u32, u32, Vec<u8>)> {
        None
    }

    /// Push the icon style onto the window itself (title bar, taskbar,
    /// Alt-Tab) so those places follow the tray setting instead of staying on
    /// the embedded colour icon forever. `TrayIconStyle::Color` and the
    /// light-taskbar `Auto` resolve to `None` pixels; the window falls back to
    /// the embedded colour icon in that case, since a missing window icon
    /// would show the platform default.
    ///
    /// The title bar is handled here via `ViewportCommand::Icon` (egui routes
    /// it to winit's SMALL-icon channel). The taskbar uses the BIG channel,
    /// which egui never updates — those pixels are queued in
    /// [`Self::pending_taskbar_icon`] and applied from `ui()` via
    /// `Window::set_taskbar_icon`.
    fn apply_window_icon(&mut self, ctx: &egui::Context) {
        let pixels = self.tray_icon_pixels();
        let icon = match &pixels {
            Some((w, h, rgba)) => Some(egui::IconData {
                width: *w,
                height: *h,
                rgba: rgba.clone(),
            }),
            None => eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png")).ok(),
        };
        if let Some(icon) = icon {
            ctx.send_viewport_cmd(egui::ViewportCommand::Icon(Some(std::sync::Arc::new(icon))));
        }
        self.pending_taskbar_icon = Some(pixels);
    }

    /// Drain a queued icon into the taskbar's BIG icon channel. egui only
    /// ever sets the SMALL (title-bar) icon, so without this the taskbar and
    /// Alt-Tab keep the executable's colour icon no matter what tray style is
    /// configured.
    fn apply_taskbar_icon(&mut self, frame: &mut eframe::Frame) {
        let Some(pixels) = self.pending_taskbar_icon.take() else {
            return;
        };
        #[cfg(windows)]
        {
            // `set_taskbar_icon` lives on the Windows-only extension trait.
            use winit::platform::windows::WindowExtWindows as _;
            let Some(window) = frame.winit_window() else {
                return;
            };
            let embedded = || {
                eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png"))
                    .ok()
                    .and_then(|d| winit::window::Icon::from_rgba(d.rgba, d.width, d.height).ok())
            };
            let icon = match pixels {
                Some((w, h, rgba)) => winit::window::Icon::from_rgba(rgba, w, h)
                    .ok()
                    .or_else(embedded),
                None => embedded(),
            };
            if let Some(icon) = icon {
                window.set_taskbar_icon(Some(icon));
            }
        }
        #[cfg(not(windows))]
        let _ = (frame, pixels);
    }

    fn tray_items(&self) -> Vec<crate::tray::TrayItem> {
        use crate::tray::TrayItem;
        let t = self.tr.tr;
        // Showing the shortcut next to each action is what makes the tray
        // menu self-teaching, the way Snipaste and PixPin do it.
        let hk = &self.config.hotkeys;
        let row = |label: &str, shortcut: &str| format!("{label}\t{shortcut}");

        // The "Pins" submenu lists the open pins grouped, so a whole group can
        // be hidden and a specific pin brought to the front without hunting
        // for it on screen.
        let mut pin_rows: Vec<TrayItem> = Vec::new();
        let mut next_id = 900u32;
        if self.pins.is_empty() {
            pin_rows.push(TrayItem::Command {
                id: 900,
                label: t.tray_no_pins.to_string(),
                command: TrayCommand::ShowWindow,
            });
        } else {
            pin_rows.push(TrayItem::Command {
                id: next_id,
                label: t.tray_arrange_pins.to_string(),
                command: TrayCommand::TilePins,
            });
            next_id += 1;
            pin_rows.push(TrayItem::Command {
                id: next_id,
                label: t.tray_align_grid.to_string(),
                command: TrayCommand::SnapPinsToGrid,
            });
            next_id += 1;
            pin_rows.push(TrayItem::Separator);

            let groups = self.config.pin_groups.clone();
            for group in &groups {
                let pins: Vec<&Pin> = self
                    .pins
                    .iter()
                    .filter(|pin| pin.group == group.id)
                    .collect();
                let mut rows: Vec<TrayItem> = Vec::new();
                rows.push(TrayItem::Command {
                    id: next_id,
                    label: if group.hidden {
                        t.pin_group_show.to_string()
                    } else {
                        t.pin_group_hide.to_string()
                    },
                    command: TrayCommand::ToggleGroup(group.id),
                });
                next_id += 1;
                if pins.is_empty() {
                    rows.push(TrayItem::Command {
                        id: next_id,
                        label: t.tray_no_pins.to_string(),
                        command: TrayCommand::ShowWindow,
                    });
                    next_id += 1;
                } else {
                    for pin in pins {
                        rows.push(TrayItem::Command {
                            id: next_id,
                            label: format!("{} {}", t.pins_title, pin.id),
                            command: TrayCommand::FocusPin(pin.id),
                        });
                        next_id += 1;
                    }
                }
                let label = if group.hidden {
                    format!("{} ({})", self.group_name(group.id), t.pin_group_hide)
                } else {
                    self.group_name(group.id)
                };
                pin_rows.push(TrayItem::Submenu {
                    id: next_id,
                    label,
                    items: rows,
                });
                next_id += 1;
            }
        }

        let items = vec![
            TrayItem::Command {
                id: 1,
                label: row(t.tray_capture_area, &hk.capture_area),
                command: TrayCommand::CaptureArea,
            },
            TrayItem::Command {
                id: 2,
                label: row(t.tray_capture_full, &hk.capture_full),
                command: TrayCommand::CaptureFull,
            },
            TrayItem::Command {
                id: 22,
                label: row(t.tray_capture_control, &hk.capture_control),
                command: TrayCommand::CaptureControl,
            },
            TrayItem::Command {
                id: 24,
                label: row(t.tray_capture_selection, &hk.capture_selection),
                command: TrayCommand::CaptureSelection,
            },
            TrayItem::Command {
                id: 3,
                label: row(t.tray_pin_clipboard, &hk.pin_clipboard),
                command: TrayCommand::PinClipboard,
            },
            TrayItem::Command {
                id: 4,
                label: row(t.tray_long_capture, &hk.long_capture),
                command: TrayCommand::LongCapture,
            },
            TrayItem::Submenu {
                id: 30,
                label: t.tray_repeat_last.to_string(),
                items: vec![
                    TrayItem::Command {
                        id: 31,
                        label: t.tray_repeat_copy.to_string(),
                        command: TrayCommand::RepeatLast(RepeatAction::Copy),
                    },
                    TrayItem::Command {
                        id: 32,
                        label: t.tray_repeat_save.to_string(),
                        command: TrayCommand::RepeatLast(RepeatAction::Save),
                    },
                    TrayItem::Command {
                        id: 33,
                        label: t.tray_repeat_pin.to_string(),
                        command: TrayCommand::RepeatLast(RepeatAction::Pin),
                    },
                ],
            },
            TrayItem::Command {
                id: 5,
                label: row(t.tray_record, &hk.record),
                command: TrayCommand::Record,
            },
            TrayItem::Command {
                id: 18,
                label: t.tray_record_voice.to_string(),
                command: TrayCommand::RecordVoice,
            },
            TrayItem::Command {
                id: 19,
                label: t.tray_edit_gif.to_string(),
                command: TrayCommand::EditGif,
            },
            TrayItem::Command {
                id: 20,
                label: t.tray_qr_gen.to_string(),
                command: TrayCommand::QrGenerator,
            },
            TrayItem::Command {
                id: 21,
                label: t.tray_trim_video.to_string(),
                command: TrayCommand::TrimLastVideo,
            },
            TrayItem::Command {
                id: 6,
                label: row(t.tray_save_last, &hk.save_last),
                command: TrayCommand::SaveLast,
            },
            TrayItem::Command {
                id: 23,
                label: row(t.tray_ai_last, &hk.ai_last),
                command: TrayCommand::AiLast,
            },
            TrayItem::Separator,
            TrayItem::Command {
                id: 7,
                label: if self.config.pin_hidden {
                    t.tray_toggle_pins_show.to_string()
                } else {
                    t.tray_toggle_pins_hide.to_string()
                },
                command: TrayCommand::TogglePins,
            },
            TrayItem::Command {
                id: 17,
                label: t.pin_restore_action.to_string(),
                command: TrayCommand::RestorePin,
            },
            TrayItem::Command {
                id: 8,
                label: t.tray_clear_history.to_string(),
                command: TrayCommand::ClearHistory,
            },
            TrayItem::Separator,
            TrayItem::Command {
                id: 9,
                label: if self.config.hotkeys_enabled {
                    t.tray_disable_hk.to_string()
                } else {
                    t.tray_enable_hk.to_string()
                },
                command: TrayCommand::ToggleHotkeys,
            },
            TrayItem::Separator,
            TrayItem::Submenu {
                id: 10,
                label: t.tray_pins_submenu.to_string(),
                items: pin_rows,
            },
            TrayItem::Command {
                id: 11,
                label: t.tray_prefs.to_string(),
                command: TrayCommand::ShowSettings,
            },
            TrayItem::Command {
                id: 12,
                label: t.tray_help.to_string(),
                command: TrayCommand::Help,
            },
            TrayItem::Command {
                id: 13,
                label: t.tray_check_update.to_string(),
                command: TrayCommand::CheckUpdate,
            },
            TrayItem::Separator,
            TrayItem::Command {
                id: 14,
                label: t.tray_show.to_string(),
                command: TrayCommand::ShowWindow,
            },
            TrayItem::Command {
                id: 15,
                label: t.tray_restart.to_string(),
                command: TrayCommand::Restart,
            },
            TrayItem::Command {
                id: 16,
                label: t.tray_quit.to_string(),
                command: TrayCommand::Quit,
            },
        ];

        // "Enhanced tray menu" off keeps only the essentials, the way
        // Snipaste's compact menu looks.
        if !self.config.enhanced_tray {
            let keep: [u32; 7] = [1, 2, 3, 11, 12, 14, 16];
            let mut basic: Vec<TrayItem> = Vec::new();
            for item in items {
                let wanted = match &item {
                    TrayItem::Command { id, .. } => keep.contains(id),
                    TrayItem::Separator => true,
                    TrayItem::Submenu { .. } => false,
                };
                if !wanted {
                    continue;
                }
                // Collapse separators left adjacent by the filtering.
                if matches!(item, TrayItem::Separator)
                    && matches!(basic.last(), Some(TrayItem::Separator) | None)
                {
                    continue;
                }
                basic.push(item);
            }
            return basic;
        }
        items
    }

    /// Drain tray menu selections and run them like the matching hotkey.
    fn poll_tray(&mut self, ctx: &egui::Context) {
        let Some(rx) = self.tray_rx.as_ref() else {
            return;
        };
        let mut commands = Vec::new();
        while let Ok(command) = rx.try_recv() {
            tracing::debug!(?command, "tray command received");
            commands.push(command);
        }
        if commands.is_empty() {
            return;
        }

        // Same guard as the hotkey path: don't start a capture/record/longshot
        // while a modal owns the screen, or while our own window (and a widget
        // in it) has focus. The tray is usually clicked while the window is
        // unfocused, so `capture_blocked_by_ui` leaves those clicks working.
        let blocked = self.capture_blocked_by_ui(ctx);
        // A previous command in this same batch may have shown + focused our
        // window (e.g. ShowSettings). egui focus state is only updated next
        // frame, so re-calling capture_blocked_by_ui() here would still read the
        // stale value and let a following CaptureArea cover the just-opened
        // window. Track it explicitly instead — reliable and focus-independent.
        let mut ui_opened_this_batch = false;

        for command in commands {
            match command {
                TrayCommand::CaptureArea => {
                    if blocked || ui_opened_this_batch {
                        continue;
                    }
                    self.begin_area(Intent::Copy, ctx)
                }
                TrayCommand::CaptureFull => {
                    if blocked || ui_opened_this_batch {
                        continue;
                    }
                    self.begin_full_copy(ctx)
                }
                TrayCommand::CaptureControl => {
                    if blocked || ui_opened_this_batch {
                        continue;
                    }
                    self.start_pending(AreaJob::Control, ctx)
                }
                TrayCommand::CaptureSelection => {
                    if blocked || ui_opened_this_batch {
                        continue;
                    }
                    self.capture_selection(ctx)
                }
                TrayCommand::PinClipboard => self.pin_clipboard(),
                TrayCommand::LongCapture => {
                    if let Some(job) = &self.long_job {
                        job.stop();
                        self.toast(self.tr.tr.long_cancelled, false);
                    } else if self.record_job.is_some() {
                        if let Some(job) = &self.record_job {
                            job.stop();
                            self.toast(self.tr.tr.stopping_recording, false);
                        }
                    } else if blocked || ui_opened_this_batch {
                        // Our window/modal owns the input; not a real request
                        // to start a session.
                    } else {
                        self.begin_area(Intent::LongShot, ctx);
                    }
                }
                TrayCommand::Record => {
                    if self.record_job.is_some() {
                        if let Some(job) = &self.record_job {
                            job.stop();
                            self.toast(self.tr.tr.stopping_recording, false);
                        }
                    } else if self.long_job.is_some() {
                        if let Some(job) = &self.long_job {
                            job.stop();
                            self.toast(self.tr.tr.long_cancelled, false);
                        }
                    } else if blocked || ui_opened_this_batch {
                        // Our window/modal owns the input; not a real request
                        // to start a session.
                    } else {
                        self.begin_area(Intent::Record, ctx);
                    }
                }
                TrayCommand::SaveLast => self.save_last(),
                TrayCommand::AiLast => self.ai_last(ctx),
                TrayCommand::RepeatLast(action) => {
                    if blocked || ui_opened_this_batch {
                        continue;
                    }
                    self.repeat_capture(action, ctx)
                }
                TrayCommand::TogglePins => self.toggle_all_pins(),
                TrayCommand::FocusPin(id) => {
                    if let Some(pin) = self.pins.iter().find(|p| p.id == id) {
                        pin.focus();
                    }
                }
                TrayCommand::TilePins => self.arrange_pins(true),
                TrayCommand::SnapPinsToGrid => self.arrange_pins(false),
                TrayCommand::RestorePin => self.restore_closed_pin(),
                TrayCommand::ToggleGroup(id) => {
                    let hidden = self
                        .config
                        .pin_groups
                        .iter()
                        .find(|g| g.id == id)
                        .map(|g| g.hidden)
                        .unwrap_or(false);
                    self.set_group_hidden(id, !hidden);
                }
                TrayCommand::ClearHistory => {
                    if self.history.is_empty() {
                        self.toast(self.tr.tr.tray_no_history_toast, true);
                    } else {
                        self.history.clear();
                        self.textures.retain(|key, _| !key.starts_with("hist-"));
                        self.hist_texture_order.clear();
                        self.toast(self.tr.tr.tray_history_cleared_toast, false);
                    }
                }
                TrayCommand::ToggleHotkeys => {
                    self.config.hotkeys_enabled = !self.config.hotkeys_enabled;
                    let _ = self.config.save();
                    self.apply_hotkey_state();
                    if self.config.hotkeys_enabled {
                        self.toast(self.tr.tr.tray_hotkeys_on_toast, false);
                    } else {
                        self.toast(self.tr.tr.tray_hotkeys_off_toast, false);
                    }
                }
                TrayCommand::CheckUpdate => {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                    ui_opened_this_batch = true;
                    self.page = Page::Settings;
                    self.settings_tab = SettingsTab::Updates;
                    // Run a real check instead of just opening a web page.
                    self.begin_update_check();
                }
                TrayCommand::Restart => {
                    self.toast(self.tr.tr.tray_restarting_toast, false);
                    self.restart_app(ctx);
                    // The process/window is going away — do not run any command
                    // that queued behind this in the same batch.
                    break;
                }
                TrayCommand::ShowSettings => {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                    ui_opened_this_batch = true;
                    self.page = Page::Settings;
                }
                TrayCommand::Help => {
                    util::open_url(&format!(
                        "https://github.com/{}/#readme",
                        crate::update::REPO
                    ));
                }
                TrayCommand::ShowWindow => {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                    ui_opened_this_batch = true;
                }
                TrayCommand::EditGif => {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                    ui_opened_this_batch = true;
                    self.page = Page::Gif;
                }
                TrayCommand::RecordVoice => {
                    self.record_voice_note();
                }
                TrayCommand::QrGenerator => {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                    ui_opened_this_batch = true;
                    self.qr_gen_open = true;
                }
                TrayCommand::TrimLastVideo => {
                    if let Some((path, duration)) = self.last_video.clone() {
                        if path.exists() && duration >= 0.5 {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                            ui_opened_this_batch = true;
                            self.trim_dialog = Some(TrimDialog::new(path, duration));
                        } else {
                            self.toast(self.tr.tr.trim_no_video, true);
                        }
                    } else {
                        self.toast(self.tr.tr.trim_no_video, true);
                    }
                }
                TrayCommand::Quit => {
                    // Mark the intent first: the close we are about to ask for
                    // comes back as a `CloseRequested` on the next frame, and
                    // `handle_close_request` would otherwise hide the window
                    // instead of letting the process exit.
                    self.quitting = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    // Stop processing the batch: a capture queued after Quit
                    // must not start during shutdown.
                    break;
                }
            }
            ctx.request_repaint();
        }
    }

    /// Write the current window size to the config, if it changed.
    ///
    /// Called at the two moments a session ends (real exit and hide-to-tray)
    /// rather than every frame, so dragging a window edge is not a config
    /// write per pixel.
    fn persist_window_size(&mut self) {
        let Some([w, h]) = self.last_window_size else {
            return;
        };
        if self.config.ui_prefs.window_size == Some([w, h]) {
            return;
        }
        self.config.ui_prefs.window_size = Some([w, h]);
        let _ = self.config.save();
    }

    /// Closing the window hides it instead of quitting when the user asked for
    /// tray behaviour, so the global hotkeys stay live.
    fn handle_close_request(&mut self, ctx: &egui::Context) {
        let wants_close = ctx.input(|i| i.viewport().close_requested());
        if !wants_close {
            return;
        }
        // "Quit" from the tray means quit, even though closing the window any
        // other way would only hide it.
        if self.quitting {
            return;
        }
        // A modal dialog owns the window's close button: clicking the system X
        // must dismiss only the dialog, not hide the whole app (and the
        // settings page the user was on) into the tray.
        if self.picker.is_some() || self.window_picker.is_some() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            if let Some(picker) = self.picker.take() {
                self.config.custom_colors = picker.custom.clone();
                let _ = self.config.save();
            }
            self.window_picker = None;
            return;
        }
        if !self.config.close_to_tray {
            return;
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
        // Hiding to the tray is how most sessions end on Windows, and it does
        // not reach `on_exit` — so remember the window size here too.
        self.persist_window_size();
        // Hidden to the tray: nothing of the UI is on screen, so give the
        // working set back instead of holding ~90 MB hostage.
        util::trim_working_set();
    }

    fn show_overlay(&mut self, ctx: &egui::Context) {
        let Some(mut session) = self.capture.take() else {
            return;
        };

        let placement = session.selection.map(|sel| {
            (
                egui::pos2(
                    session.monitor.rect.x as f32 + sel.x,
                    session.monitor.rect.y as f32 + sel.y,
                ),
                egui::vec2(sel.w, sel.h),
            )
        });

        // Remember the region (monitor + physical rectangle) so "repeat last
        // capture" can grab the exact same area without re-selecting.
        if let Some(sel) = session.selection {
            self.last_region = Some((
                session.monitor.id,
                crate::util::PhysRect {
                    x: session.monitor.rect.x + sel.x.round() as i32,
                    y: session.monitor.rect.y + sel.y.round() as i32,
                    w: sel.w.round().max(2.0) as u32,
                    h: sel.h.round().max(2.0) as u32,
                },
            ));
        }

        let viewport_id = egui::ViewportId::from_hash_of(("pinsight-overlay", session.monitor.id));
        let builder = session.viewport_builder();
        let mut outcome = None;
        let mut embedded = false;
        ctx.show_viewport_immediate(viewport_id, builder, |ui, class| {
            if matches!(class, egui::ViewportClass::EmbeddedWindow) {
                embedded = true;
                ui.label("PinSight is running in embedded-viewport mode.");
            }
            outcome = session.show(ui);
        });

        match outcome {
            Some(outcome) => self.finish_overlay(outcome, placement, ctx),
            None => {
                self.capture = Some(session);
                if embedded {
                    self.toast(self.tr.tr.embed_unsupported, true);
                    self.capture = None;
                }
            }
        }
    }

    fn finish_overlay(
        &mut self,
        outcome: OverlayOutcome,
        placement: Option<(egui::Pos2, egui::Vec2)>,
        ctx: &egui::Context,
    ) {
        match outcome {
            OverlayOutcome::Cancel => {}
            OverlayOutcome::Color(rgb) => {
                if let Some(picker) = self.picker.as_mut() {
                    picker.set_rgb(rgb);
                }
            }
            OverlayOutcome::Image { action, image } => {
                // Whatever the user did with it, this is now the latest capture.
                self.last_capture_at = Some(Instant::now());
                let arc = Arc::new(image.clone());
                self.last_image = Some(arc.clone());
                self.push_history(&arc);
                match action {
                    OverlayAction::Copy => match copy_to_clipboard(&self.config, &image) {
                        Ok(()) => {
                            if self.config.clipboard_mode != config::ClipboardMode::Disabled {
                                self.toast(self.tr.tr.copied, false)
                            }
                        }
                        Err(err) => {
                            self.toast(format!("{}: {err}", self.tr.tr.clipboard_error), true)
                        }
                    },
                    OverlayAction::Pin => {
                        let (pos, size) = placement.unwrap_or_else(|| {
                            (
                                egui::pos2(240.0, 240.0),
                                egui::vec2(image.width() as f32, image.height() as f32),
                            )
                        });
                        self.add_pin_at(image, pos, size, None);
                        self.toast(self.tr.tr.pinned, false);
                    }
                    OverlayAction::Save => {
                        match util::save_image(&image, &self.config.save_dir, &self.save_options())
                        {
                            Ok(path) => {
                                self.last_saved = Some(path.clone());
                                if self.config.capture_sound_save {
                                    util::play_notification(self.config.sound_file.as_deref());
                                }
                                self.toast(
                                    format!("{}: {}", self.tr.tr.saved, path.display()),
                                    false,
                                );
                            }
                            Err(err) => {
                                self.toast(format!("{}: {err}", self.tr.tr.save_failed), true)
                            }
                        }
                    }
                    OverlayAction::Upload => {
                        let mut upload_cfg = self.config.upload.clone();
                        // Local backend with no folder configured: fall back to
                        // `<save_dir>/uploaded` so Upload works with zero setup.
                        if upload_cfg.backend == crate::config::UploadBackend::Local
                            && upload_cfg.local.folder.as_os_str().is_empty()
                        {
                            upload_cfg.local.folder = self.config.save_dir.join("uploaded");
                        }
                        let (tx, rx) = std::sync::mpsc::channel();
                        std::thread::spawn(move || {
                            let result = crate::upload::upload_image(&image, &upload_cfg)
                                .map_err(|e| e.to_string());
                            let _ = tx.send(result);
                        });
                        self.upload_rx = Some(rx);
                        self.toast(self.tr.tr.uploading, false);
                    }
                    OverlayAction::Start | OverlayAction::StartManual | OverlayAction::Cancel => {}
                }
            }
            OverlayOutcome::StartLongShot {
                monitor_id,
                region,
                manual,
            } => {
                if self.long_job.is_some() {
                    self.toast(self.tr.tr.capture_in_progress, true);
                    return;
                }
                self.warn_if_hdr_monitor(monitor_id);
                self.park_root(ctx);
                self.long_job = Some(longshot::start(
                    monitor_id,
                    region,
                    longshot::LongShotOptions {
                        max_height: self.config.long_capture_max_height,
                        direction: if self.config.long_capture_horizontal {
                            longshot::Direction::Horizontal
                        } else {
                            longshot::Direction::Vertical
                        },
                        // Auto mode: the configured number of notches per step
                        // (a single notch barely moves the page on some
                        // machines; four reliably scrolls, and when it
                        // overshoots a frame the stitcher appends the whole
                        // frame so nothing is lost). Manual mode passes 0:
                        // PinSight does not scroll — the user rolls the wheel
                        // and decides how long the capture is, which is the
                        // reliable fallback for windows that ignore the posted
                        // wheel.
                        scroll_ticks: if manual {
                            0
                        } else {
                            self.config.long_scroll_ticks.clamp(1, 24)
                        },
                        scroll_delay: Duration::from_millis(
                            self.config.long_scroll_delay_ms.clamp(80, 3000) as u64,
                        ),
                        diff_threshold: self.config.long_diff_threshold.clamp(0.1, 32.0),
                        idle_limit: self.config.long_idle_limit.clamp(1, 120),
                        manual_idle_limit: self.config.long_manual_idle_limit.clamp(1, 600),
                        max_frames: self.config.long_max_frames.clamp(10, 5000),
                    },
                ));
                self.toast(
                    if manual {
                        self.tr.tr.long_manual_started
                    } else {
                        self.tr.tr.long_started
                    },
                    false,
                );
                ctx.request_repaint_after(Duration::from_millis(200));
            }
            OverlayOutcome::StartRecording { monitor_id, region } => {
                if self.record_job.is_some() {
                    self.toast(self.tr.tr.already_recording, true);
                    return;
                }
                self.warn_if_hdr_monitor(monitor_id);
                self.park_root(ctx);
                let job = record::start(
                    monitor_id,
                    region,
                    &self.config.save_dir,
                    &self.save_options(),
                    self.config.record_max_seconds,
                    self.record_options(),
                );
                let path = job.path.clone();
                self.record_job = Some(job);
                self.toast(
                    format!("{}: {}", self.tr.tr.act_record_title, path.display()),
                    false,
                );
                ctx.request_repaint_after(Duration::from_millis(200));
            }
        }
    }

    // ---- settings helpers -------------------------------------------------

    /// Warn once when a capture lands on an HDR display — the washed-out
    /// frames are a pipeline behaviour, not a bug the user caused.
    fn warn_if_hdr_monitor(&mut self, monitor_id: u32) {
        if let Ok(info) = capture::find_monitor(monitor_id) {
            if crate::hdr::is_hdr(&info.rect) {
                self.toast(self.tr.tr.hdr_toast, false);
            }
        }
    }

    fn apply_theme(&mut self, ctx: &egui::Context) {
        theme::apply(
            ctx,
            self.config.theme,
            self.config.accent,
            self.config.accent_custom,
            self.config.ui_prefs.liquid_glass,
        );
        let _ = self.config.save();
        ctx.request_repaint();
    }

    fn apply_fonts(&mut self, ctx: &egui::Context) {
        self.font_report = fonts::apply(
            ctx,
            self.config.lang,
            self.config.font,
            self.config.font_path.as_deref(),
            self.config.font_family.as_deref(),
            self.config.font_size_pt,
        );
        if self.font_report.warnings.is_empty() {
            self.toast(self.tr.tr.font_loaded, false);
        } else {
            self.toast(self.tr.tr.font_missing, true);
        }
        ctx.request_repaint();
    }

    /// Register or release the global hotkeys, according to
    /// [`Config::hotkeys_enabled`].
    fn apply_hotkey_state(&mut self) {
        if self.config.hotkeys_enabled {
            self.hotkeys
                .rebind(&self.config.hotkeys, &self.config.pin_groups);
        } else {
            self.hotkeys.unbind_all();
        }
    }

    /// Show or hide every open pin at once.
    fn toggle_all_pins(&mut self) {
        if self.pins.is_empty() {
            return;
        }
        let hidden = !self.config.pin_hidden;
        self.config.pin_hidden = hidden;
        let _ = self.config.save();
        for pin in self.pins.iter_mut() {
            pin.set_visible(!hidden);
        }
        if hidden {
            self.toast(self.tr.tr.tray_pins_hidden_toast, false);
        } else {
            self.toast(self.tr.tr.tray_pins_shown_toast, false);
        }
    }

    /// Tile every open pin into a non-overlapping grid (`tile == true`), or
    /// round each pin's current position to the snap grid (`tile == false`).
    /// The geometry lives in `pin_layout`; this wires it to the live pins and
    /// keeps their stored coordinates in sync (so a restored pin returns here).
    fn arrange_pins(&mut self, tile: bool) {
        if self.pins.is_empty() {
            self.toast(self.tr.tr.tray_no_pins, true);
            return;
        }
        let area = match capture::monitors() {
            Ok(monitors) => monitors
                .iter()
                .find(|mon| mon.primary)
                .or_else(|| monitors.first())
                .map(|mon| mon.rect)
                .unwrap_or(crate::util::PhysRect {
                    x: 0,
                    y: 0,
                    w: 1920,
                    h: 1080,
                }),
            Err(_) => crate::util::PhysRect {
                x: 0,
                y: 0,
                w: 1920,
                h: 1080,
            },
        };

        let boxes: Vec<crate::pin_layout::PinBox> = self
            .pins
            .iter()
            .map(|p| crate::pin_layout::PinBox {
                id: p.id,
                w: (p.width as f32 * p.zoom).max(1.0) as u32,
                h: (p.height as f32 * p.zoom).max(1.0) as u32,
            })
            .collect();

        // `tile` / `snap` preserve input order, so the result lines up with
        // `self.pins` and we can zip without a lookup table.
        let moves: Vec<(u64, i32, i32)> = if tile {
            crate::pin_layout::tile(&boxes, area, 8)
        } else {
            let current: Vec<(u64, i32, i32)> =
                self.pins.iter().map(|p| (p.id, p.x, p.y)).collect();
            crate::pin_layout::snap(&current, self.config.pin_grid)
        };

        for (pin, &(_, x, y)) in self.pins.iter_mut().zip(moves.iter()) {
            pin.move_to(x, y);
        }

        if tile {
            self.toast(self.tr.tr.tray_arranged_toast, false);
        } else {
            self.toast(self.tr.tr.tray_aligned_toast, false);
        }
    }

    /// Relaunch the process.
    ///
    /// The current instance exits and a fresh one starts, so an updated
    /// binary takes effect without the user hunting for the exe.
    fn restart_app(&mut self, ctx: &egui::Context) {
        // Release the single-instance slot BEFORE spawning: the fresh process
        // must be able to take it. Spawned first and released last, the new
        // instance would see the mutex still held by this dying process,
        // raise the closing window and exit — a restart that only quits.
        self.instance_guard = None;
        if let Ok(exe) = std::env::current_exe() {
            let _ = std::process::Command::new(exe)
                .args(std::env::args().skip(1))
                .spawn();
        }
        // Same path as the tray's "Quit": mark the intent, then ask the
        // window to close so the process exits instead of hiding.
        self.quitting = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    /// Relaunch through the UAC prompt so the new process runs elevated.
    ///
    /// `ShellExecuteW` with the `runas` verb is the only way to ask for
    /// elevation from a running process: `CreateProcess` cannot raise the
    /// integrity level, and a scheduled-task trick would leave a stray entry.
    #[cfg(windows)]
    fn restart_elevated(&mut self, ctx: &egui::Context) {
        use windows::Win32::UI::Shell::ShellExecuteW;
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
        use windows::core::HSTRING;

        let Ok(exe) = std::env::current_exe() else {
            self.toast(self.tr.tr.gen_admin_failed, true);
            return;
        };
        let verb = HSTRING::from("runas");
        let file = HSTRING::from(exe.as_os_str());
        let result = unsafe { ShellExecuteW(None, &verb, &file, None, None, SW_SHOWNORMAL) };
        // ShellExecuteW returns a value > 32 on success (an HINSTANCE cast).
        if result.0 as isize <= 32 {
            self.toast(self.tr.tr.gen_admin_failed, true);
            return;
        }
        // The elevated process is launching: free the slot so it can take it
        // (same race as `restart_app`).
        self.instance_guard = None;
        self.quitting = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    #[cfg(not(windows))]
    fn restart_elevated(&mut self, _ctx: &egui::Context) {
        self.toast(self.tr.tr.gen_admin_failed, true);
    }

    fn set_language(&mut self, lang: Lang, ctx: &egui::Context) {
        self.config.lang = lang;
        self.tr.set(lang);
        // "Auto" fonts follow the language, so refresh them.
        if self.config.font == FontKind::Auto {
            self.font_report = fonts::apply(
                ctx,
                lang,
                self.config.font,
                self.config.font_path.as_deref(),
                self.config.font_family.as_deref(),
                self.config.font_size_pt,
            );
        }
        let _ = self.config.save();
        ctx.request_repaint();
        // The tray labels AND the hover tip are translated, so refresh both
        // on language change.
        if let Some(tray) = self.tray.as_ref() {
            tray.set_items(self.tray_items());
            tray.set_tip(self.tr.tr.tray_tip.to_string());
        }
    }

    // ---- view -------------------------------------------------------------

    /// Invisible resize grips along the window edges. A frameless window no
    /// longer has the OS size borders, so we forward edge drags to winit's
    /// native resize (which keeps platform behaviour for min/max and snapping).
    fn window_resize_grips(&mut self, ui: &mut egui::Ui) {
        use egui::viewport::ResizeDirection as RD;
        let rect = ui.max_rect();
        let band = 6.0;
        let corner = 16.0;
        let dirs: [(egui::Rect, RD); 8] = [
            (
                egui::Rect::from_min_max(rect.min, egui::pos2(rect.max.x, rect.min.y + band)),
                RD::North,
            ),
            (
                egui::Rect::from_min_max(egui::pos2(rect.min.x, rect.max.y - band), rect.max),
                RD::South,
            ),
            (
                egui::Rect::from_min_max(rect.min, egui::pos2(rect.min.x + band, rect.max.y)),
                RD::West,
            ),
            (
                egui::Rect::from_min_max(egui::pos2(rect.max.x - band, rect.min.y), rect.max),
                RD::East,
            ),
            (
                egui::Rect::from_min_max(
                    rect.min,
                    egui::pos2(rect.min.x + corner, rect.min.y + corner),
                ),
                RD::NorthWest,
            ),
            (
                egui::Rect::from_min_max(
                    egui::pos2(rect.max.x - corner, rect.min.y),
                    egui::pos2(rect.max.x, rect.min.y + corner),
                ),
                RD::NorthEast,
            ),
            (
                egui::Rect::from_min_max(
                    egui::pos2(rect.min.x, rect.max.y - corner),
                    egui::pos2(rect.min.x + corner, rect.max.y),
                ),
                RD::SouthWest,
            ),
            (
                egui::Rect::from_min_max(
                    egui::pos2(rect.max.x - corner, rect.max.y - corner),
                    rect.max,
                ),
                RD::SouthEast,
            ),
        ];
        for (grip, dir) in dirs {
            let resp = ui.interact(
                grip,
                ui.scope_id().with(("pinsight-resize", dir as u8)),
                egui::Sense::drag(),
            );
            if resp.drag_started() {
                ui.ctx()
                    .send_viewport_cmd(egui::ViewportCommand::BeginResize(dir));
            }
        }
    }

    /// Native-looking title bar drawn in place of the OS caption. The strip
    /// (except the buttons) is a drag handle; double-click toggles fullscreen,
    /// like a native title bar.
    fn custom_title_bar(&mut self, ui: &mut egui::Ui, p: &Palette) {
        let t = self.tr.tr;
        let height = ui::title_bar_height(ui);
        let fullscreen = ui.input(|i| i.viewport().fullscreen).unwrap_or(false);
        let rail_fill = p.rail_fill();

        let (rect, response) = ui.allocate_exact_size(
            egui::vec2(ui.available_width(), height),
            egui::Sense::click_and_drag(),
        );

        // Drag the window by the bar: egui forwards this to winit as a native
        // caption drag on Windows/macOS/X11.
        if response.drag_started() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        if response.double_clicked() {
            ui.ctx()
                .send_viewport_cmd(egui::ViewportCommand::Fullscreen(!fullscreen));
        }

        if ui.is_rect_visible(rect) {
            let painter = ui.painter();
            painter.rect_filled(rect, 0.0, rail_fill);
            // Hairline divider, same colour family as card strokes.
            painter.line_segment(
                [
                    egui::pos2(rect.left(), rect.bottom() - 0.5),
                    egui::pos2(rect.right(), rect.bottom() - 0.5),
                ],
                egui::Stroke::new(0.5, p.stroke),
            );

            // App mark: the same viewfinder used by the nav rail, flat and
            // without a rounded plate, so the bar reads as one calm surface.
            let mark_size = (height - 14.0).clamp(16.0, 22.0);
            let mark = egui::Rect::from_center_size(
                egui::pos2(rect.left() + 14.0 + mark_size * 0.5, rect.center().y),
                egui::Vec2::splat(mark_size),
            );
            ui::paint_icon(painter, mark, Icon::Crop, p.accent, 1.9);
            painter.text(
                egui::pos2(mark.right() + 9.0, rect.center().y),
                egui::Align2::LEFT_CENTER,
                "PinSight",
                egui::FontId::proportional(ui::body_size(ui) * 0.95),
                p.text,
            );
        }

        // Window controls live inside the bar's right edge. Placing them with
        // `allocate_ui_at_rect` keeps them on the same row as the drag region
        // (a fresh layout would start a new row below the bar).
        let btn = height;
        let controls_w = btn * 3.0;
        let controls_rect = egui::Rect::from_min_max(
            egui::pos2(rect.right() - controls_w, rect.top()),
            egui::pos2(rect.right(), rect.bottom()),
        );
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(controls_rect)
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
            |ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                let ctx = ui.ctx().clone();
                if ui::icon_button(ui, p, Icon::Close, false, t.win_close).clicked() {
                    // Route through the normal close path so close-to-tray and
                    // modal-dialog dismissal still apply.
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                let (icon, tip) = if fullscreen {
                    (Icon::Restore, t.win_restore)
                } else {
                    (Icon::Maximize, t.win_maximize)
                };
                if ui::icon_button(ui, p, icon, false, tip).clicked() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(!fullscreen));
                }
                if ui::icon_button(ui, p, Icon::Minimize, false, t.win_minimize).clicked() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                }
            },
        );
    }

    fn nav_rail(&mut self, ui: &mut egui::Ui, p: &Palette) {
        let t = self.tr.tr;
        ui.vertical_centered(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(38.0, 38.0), egui::Sense::hover());
            ui.painter().rect_filled(rect, 12.0, p.accent);
            ui::paint_icon(ui.painter(), rect.shrink(9.0), Icon::Crop, p.on_accent, 2.0);
            ui.add_space(16.0);
            if ui::nav_button_with_tip(
                ui,
                p,
                Icon::Crop,
                t.nav_capture,
                self.page == Page::Capture,
                &nav_tooltip(t.capture_title, 1),
            )
            .clicked()
            {
                self.page = Page::Capture;
            }
            ui.add_space(4.0);
            if ui::nav_button_with_tip(
                ui,
                p,
                Icon::Image,
                t.nav_history,
                self.page == Page::History,
                &nav_tooltip(t.history_title, 2),
            )
            .clicked()
            {
                self.page = Page::History;
            }
            ui.add_space(4.0);
            if ui::nav_button_with_tip(
                ui,
                p,
                Icon::Layers,
                t.nav_pins,
                self.page == Page::Pins,
                &nav_tooltip(t.pins_title, 3),
            )
            .clicked()
            {
                self.page = Page::Pins;
            }
            ui.add_space(4.0);
            if ui::nav_button_with_tip(
                ui,
                p,
                Icon::Film,
                t.nav_gif,
                self.page == Page::Gif,
                &nav_tooltip(t.gif_title, 4),
            )
            .clicked()
            {
                self.page = Page::Gif;
            }
            ui.add_space(4.0);
            if ui::nav_button_with_tip(
                ui,
                p,
                Icon::Settings,
                t.nav_settings,
                self.page == Page::Settings,
                &nav_tooltip(t.settings_title, 5),
            )
            .clicked()
            {
                self.page = Page::Settings;
            }
        });

        ui.with_layout(egui::Layout::bottom_up(egui::Align::Center), |ui| {
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(format!("v{}", env!("CARGO_PKG_VERSION")))
                    .size(ui::scaled(ui, 10.0))
                    .color(p.text_weak),
            );
            if self.mcp_active() {
                let (rect, _) =
                    ui.allocate_exact_size(egui::vec2(20.0, 12.0), egui::Sense::hover());
                ui.painter().circle_filled(rect.center(), 3.5, p.success);
            }
        });
    }

    fn page_header(&mut self, ui: &mut egui::Ui, p: &Palette, title: &str, subtitle: &str) {
        ui.horizontal(|ui| {
            // A short accent rule reads as a section marker in macOS Settings
            // and iOS grouped lists, without the heavy bordered header panels
            // that made the old pages look like debug forms.
            let (bar, _) =
                ui.allocate_exact_size(egui::vec2(3.0, ui::scaled(ui, 34.0)), egui::Sense::hover());
            ui.painter().rect_filled(bar, 1.5, p.accent);
            ui.add_space(10.0);
            ui.vertical(|ui| {
                ui.label(
                    egui::RichText::new(title)
                        .size(ui::scaled(ui, 22.0))
                        .strong()
                        .color(p.text),
                );
                ui.add_space(1.0);
                ui.label(
                    egui::RichText::new(subtitle)
                        .size(ui::scaled(ui, 12.0))
                        .color(p.text_weak),
                );
            });
            // Show a positive MCP indicator only when it is actually on. An
            // "MCP off" pill here used to duplicate the home capability strip
            // (the exact redundancy the UI audit flagged); a green "MCP on"
            // badge is rare, informative, and keeps the header useful.
            if self.mcp_active() {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui::pill(ui, p, self.tr.tr.mcp_on, p.success);
                });
            }
        });
        ui.add_space(14.0);
    }

    /// Gallery of captures in the save directory.
    fn history_page(&mut self, ui: &mut egui::Ui, p: &Palette) {
        let t = self.tr.tr;
        let ctx = ui.ctx().clone();
        self.page_header(ui, p, t.history_title, t.history_subtitle);

        let files = self.scan_history();
        if files.is_empty() {
            // An empty gallery used to be one grey line of text. It is the
            // first thing a new user sees after clicking "History", so it now
            // follows the same shape as the empty Pins page: what this page
            // is for, plus the one button that fills it.
            ui::card(ui, p, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(28.0);
                    let (rect, _) =
                        ui.allocate_exact_size(egui::vec2(52.0, 52.0), egui::Sense::hover());
                    ui.painter().rect_filled(rect, 16.0, p.accent_soft);
                    ui::paint_icon(ui.painter(), rect.shrink(13.0), Icon::Image, p.accent, 1.8);
                    ui.add_space(12.0);
                    ui.label(
                        egui::RichText::new(t.history_empty)
                            .size(ui::scaled(ui, 15.0))
                            .strong()
                            .color(p.text),
                    );
                    ui.add_space(2.0);
                    ui.label(
                        egui::RichText::new(t.history_empty_hint)
                            .size(ui::scaled(ui, 12.0))
                            .color(p.text_weak),
                    );
                    ui.add_space(16.0);
                    if ui::primary_button(ui, p, t.act_area_title).clicked() {
                        self.begin_area(Intent::Copy, &ctx);
                    }
                    ui.add_space(28.0);
                });
            });
            return;
        }

        // ---- gallery search (#132) --------------------------------------
        // Drive the background OCR indexer and collect what it produced, so
        // the filter below always sees the freshest recognised text.
        let snapshot: Vec<(PathBuf, std::time::SystemTime)> =
            files.iter().map(|f| (f.path.clone(), f.modified)).collect();
        self.history_search.index.poll();
        self.history_search.index.ensure_started(&snapshot);
        let indexing = self.history_search.index.pending();

        // Search box + quiet indexing progress.
        let focus_search = std::mem::take(&mut self.focus_history_search);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(8.0, 0.0);
            // A fixed 300 px box pushed the hint past the panel edge in a
            // narrow window, where it overlapped the box. Cap the box at the
            // room actually left after reserving a column for the hint.
            let hint_w = ui.available_width() * 0.4;
            let box_w = (ui.available_width() - hint_w - 8.0).clamp(140.0, 300.0);
            let box_response = ui.add(
                egui::TextEdit::singleline(&mut self.history_search.query)
                    .hint_text(t.hist_search)
                    .desired_width(box_w),
            );
            if focus_search {
                box_response.request_focus();
            }
            // The arrow-key grid is invisible until you press an arrow, so
            // the hint sits next to the search box where the eye already is.
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    egui::RichText::new(t.hist_keys_hint)
                        .size(ui::scaled(ui, 11.0))
                        .color(p.text_weak),
                );
            });
            if indexing > 0 {
                let done = files.len().saturating_sub(indexing);
                let progress = t
                    .hist_indexing
                    .replace("{done}", &done.to_string())
                    .replace("{total}", &files.len().to_string());
                ui.label(
                    egui::RichText::new(progress)
                        .size(ui::scaled(ui, 11.0))
                        .color(p.text_weak),
                );
            }
        });
        ui.add_space(6.0);

        let query = self.history_search.query.clone();
        let filtered: Vec<HistoryFile> = files
            .iter()
            .filter(|f| {
                self.history_search
                    .index
                    .matches(&f.path, f.modified, &query)
            })
            .cloned()
            .collect();
        let searching = !query.trim().is_empty();
        if filtered.is_empty() && searching {
            ui.label(egui::RichText::new(t.hist_no_match).color(p.text_weak));
            ui.add_space(6.0);
            if ui::link_button(ui, p, Icon::Close, t.history_clear_search).clicked() {
                self.history_search.query.clear();
            }
            return;
        }

        let files = filtered;

        let sel_count = self.history_selection.len();
        let armed = self.history_delete_armed;
        let mut to_pin: Option<PathBuf> = None;
        let mut to_delete: Option<PathBuf> = None;
        let mut to_edit: Option<PathBuf> = None;
        let mut to_toggle: Option<PathBuf> = None;
        let mut select_all = false;
        let mut clear_sel = false;
        let mut export = false;
        let mut upload_selected = false;
        let mut rename_selected = false;
        let mut arm_delete = false;
        let mut delete_selected = false;
        let mut arm_clear_all = false;
        let mut clear_all = false;

        // Toolbar: batch actions over the ticked items.
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(8.0, 0.0);
            if ui::button(ui, p, t.history_select_all).clicked() {
                select_all = true;
            }
            if sel_count > 0 {
                if ui::button(ui, p, t.history_clear_sel).clicked() {
                    clear_sel = true;
                }
                if ui::primary_button(ui, p, &format!("{} ({})", t.history_export_pdf, sel_count))
                    .clicked()
                {
                    export = true;
                }
                if ui::button(ui, p, &format!("{} ({})", t.history_upload_sel, sel_count)).clicked()
                {
                    upload_selected = true;
                }
                if ui::button(ui, p, &format!("{} ({})", t.history_rename_sel, sel_count)).clicked()
                {
                    rename_selected = true;
                }
                // Delete the ticked captures. The first press only arms the
                // action (and turns the label red) so a misclick can never wipe
                // a large selection; the second press performs it.
                // The button and its confirm state both say how many are
                // affected; "确认删除 N 项" is unambiguous even with a large
                // selection, which a bare "press again" was not.
                let del_label = if armed {
                    format!(
                        "{} ({})",
                        t.history_delete_confirm_n
                            .replace("{n}", &sel_count.to_string()),
                        sel_count
                    )
                } else {
                    format!("{} ({})", t.history_delete_sel, sel_count)
                };
                let del = ui::button(ui, p, &del_label);
                if del.clicked() {
                    if armed {
                        delete_selected = true;
                    } else {
                        arm_delete = true;
                    }
                }
                if armed {
                    ui.label(
                        egui::RichText::new(t.history_delete_confirm)
                            .size(ui::scaled(ui, 11.5))
                            .color(p.danger),
                    );
                }
                ui.label(
                    egui::RichText::new(format!("{} {}", sel_count, t.history_selected))
                        .color(p.text_weak),
                );
            }
            // "Clear all" sits at the far right, apart from the batch actions
            // that only apply to a selection. It is the single most
            // destructive button in the app, so it carries the same two-step
            // guard as "delete selected", and the files still only go to the
            // trash — with the same undo bar.
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let label = if self.history_clear_armed {
                    format!("{} {}?", t.hist_clear_all, files.len())
                } else {
                    t.hist_clear_all.to_string()
                };
                if ui::link_button(ui, p, Icon::Trash, &label)
                    .on_hover_text(if self.history_clear_armed {
                        t.hist_clear_all_confirm
                            .replace("{n}", &files.len().to_string())
                    } else {
                        t.hist_clear_all.to_string()
                    })
                    .clicked()
                {
                    if self.history_clear_armed {
                        clear_all = true;
                    } else {
                        arm_clear_all = true;
                    }
                }
                if self.history_clear_armed {
                    ui.label(
                        egui::RichText::new(
                            t.hist_clear_all_confirm
                                .replace("{n}", &files.len().to_string()),
                        )
                        .size(ui::scaled(ui, 11.5))
                        .color(p.danger),
                    );
                }
            });
        });
        ui.add_space(8.0);

        // ---- keyboard navigation --------------------------------------
        // Photos, Finder and every web gallery let you arrow through the grid
        // and open the tile with the keyboard. The cursor only exists once
        // the user asks for it (an arrow key), so it never appears on its own
        // and never steals Enter from a focused control.
        const TILE_W: f32 = 168.0;
        const TILE_H: f32 = 112.0;
        const TILE_GAP: f32 = 10.0;
        let columns =
            (((ui.available_width() + TILE_GAP) / (TILE_W + TILE_GAP)).floor() as usize).max(1);
        let grid_len = files.len();
        // A stale index (the list shrank after a delete or a search) must not
        // point past the end.
        let mut focus = self.history_focus.filter(|&i| i < grid_len);
        let typing = ui.memory(|m| m.focused().is_some());
        if !typing {
            let (left, right, up, down, enter) = ui.input(|i| {
                (
                    i.key_pressed(egui::Key::ArrowLeft),
                    i.key_pressed(egui::Key::ArrowRight),
                    i.key_pressed(egui::Key::ArrowUp),
                    i.key_pressed(egui::Key::ArrowDown),
                    i.key_pressed(egui::Key::Enter),
                )
            });
            if left || right || up || down {
                focus = Some(grid_focus(focus, grid_len, columns, left, right, up, down));
            }
            if enter {
                if let Some(i) = focus {
                    to_edit = Some(files[i].path.clone());
                }
            }
        }
        self.history_focus = focus;

        // Group the grid by recency, the way Photos and Gmail do: a flat
        // reverse-chronological wall of thumbnails gives no clue where
        // "yesterday" ends. The buckets are computed once so the header order
        // is stable while the OCR index fills in.
        let now = std::time::SystemTime::now();
        let buckets: Vec<(HistoryBucket, Vec<&HistoryFile>)> = {
            let mut out: Vec<(HistoryBucket, Vec<&HistoryFile>)> = Vec::new();
            for f in &files {
                let bucket = history_bucket(f.modified, now);
                match out.last_mut() {
                    Some((last, items)) if *last == bucket => items.push(f),
                    _ => out.push((bucket, vec![f])),
                }
            }
            out
        };

        egui::ScrollArea::vertical()
            .id_salt("pinsight-history-scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for (bucket, items) in &buckets {
                    if buckets.len() > 1 {
                        ui.add_space(4.0);
                        ui.label(
                            egui::RichText::new(bucket_label(*bucket, t))
                                .size(ui::scaled(ui, 12.0))
                                .strong()
                                .color(p.text_weak),
                        );
                        ui.add_space(6.0);
                    }
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = egui::vec2(10.0, 10.0);
                        for f in items {
                            let Some(tex) = self.history_texture(ui.ctx(), &f.path) else {
                                continue;
                            };
                            let size = egui::vec2(TILE_W, TILE_H);
                            let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
                            let selected = self.history_selection.contains(&f.path);
                            // The tile the keyboard is on, drawn the way macOS
                            // draws a focused item: an accent ring, no wash.
                            let index = files
                                .iter()
                                .position(|x| x.path == f.path)
                                .unwrap_or(usize::MAX);
                            if self.history_focus == Some(index) {
                                ui.painter().rect_stroke(
                                    rect.expand(2.0),
                                    10.0,
                                    egui::Stroke::new(2.0, p.accent),
                                    egui::StrokeKind::Outside,
                                );
                            }
                            ui.painter().image(
                                tex.id(),
                                rect,
                                egui::Rect::from_min_max(
                                    egui::pos2(0.0, 0.0),
                                    egui::pos2(1.0, 1.0),
                                ),
                                egui::Color32::WHITE,
                            );
                            // Selection tick in the top-left corner; its hit area is
                            // carved out of the tile click below so pinning and
                            // ticking never fire on the same press.
                            let cb = egui::Rect::from_min_size(rect.min, egui::vec2(22.0, 22.0));
                            Self::draw_checkbox(ui, p, cb, selected);
                            // Quick actions appear in the top-right corner on
                            // hover, so pinning and deleting stay one click
                            // away without polluting the resting grid. Same
                            // carve-out rule as the checkbox.
                            let quick = if resp.hovered() {
                                Self::draw_tile_quick_actions(ui, p, rect)
                            } else {
                                TileQuick::None
                            };
                            if resp.clicked() {
                                let pos =
                                    ui.input(|i| i.pointer.interact_pos()).unwrap_or(rect.min);
                                match quick {
                                    TileQuick::Pin if rect.contains(pos) => {
                                        to_pin = Some(f.path.clone())
                                    }
                                    TileQuick::Delete if rect.contains(pos) => {
                                        to_delete = Some(f.path.clone())
                                    }
                                    _ if cb.contains(pos) => to_toggle = Some(f.path.clone()),
                                    // A click on the picture itself opens it, the
                                    // way it does in every photo library. It used
                                    // to pin, which is the one thing a user does
                                    // not expect from clicking a picture, and it
                                    // left the editor (what the README promises)
                                    // reachable only through the context menu.
                                    _ => to_edit = Some(f.path.clone()),
                                }
                            }
                            resp.context_menu(|ui| {
                                if ui.button(t.history_edit).clicked() {
                                    to_edit = Some(f.path.clone());
                                    ui.close();
                                }
                                if ui.button(t.history_pin).clicked() {
                                    to_pin = Some(f.path.clone());
                                    ui.close();
                                }
                                if ui.button(t.history_delete).clicked() {
                                    to_delete = Some(f.path.clone());
                                    ui.close();
                                }
                            });
                            // Hover carries what a thumbnail cannot: the file
                            // name and how long ago it was taken.
                            resp.on_hover_text(format!(
                                "{}\n{}",
                                f.path
                                    .file_name()
                                    .map(|n| n.to_string_lossy().into_owned())
                                    .unwrap_or_default(),
                                relative_age(now.duration_since(f.modified).unwrap_or_default(), t)
                            ));
                        }
                    });
                }
            });

        if select_all {
            self.history_selection = files.iter().map(|f| f.path.clone()).collect();
            self.history_delete_armed = false;
            self.history_clear_armed = false;
        }
        if clear_sel {
            self.history_selection.clear();
            self.history_delete_armed = false;
            self.history_clear_armed = false;
        }
        if let Some(path) = to_toggle {
            if !self.history_selection.remove(&path) {
                self.history_selection.insert(path);
            }
            // Any change to what is ticked invalidates a pending confirm.
            self.history_delete_armed = false;
        }
        if let Some(path) = to_edit {
            let ctx = ui.ctx().clone();
            self.edit_history_file(&path, &ctx);
        }
        if let Some(path) = to_pin {
            self.pin_history_file(&path);
        }
        if arm_delete {
            self.history_delete_armed = true;
        }
        if arm_clear_all {
            self.history_clear_armed = true;
        }
        if clear_all {
            self.history_clear_armed = false;
            self.history_delete_armed = false;
            self.history_selection.clear();
            let paths: Vec<PathBuf> = files.iter().map(|f| f.path.clone()).collect();
            self.delete_captures(&paths);
        }
        if delete_selected {
            let paths: Vec<PathBuf> = self.history_selection.iter().cloned().collect();
            self.history_selection.clear();
            self.history_delete_armed = false;
            self.delete_captures(&paths);
        }
        if let Some(path) = to_delete {
            self.history_selection.remove(&path);
            self.history_delete_armed = false;
            self.delete_captures(&[path]);
        }
        if export {
            self.export_history_pdf(&files);
        }
        if upload_selected {
            self.upload_history_selected(&files);
        }
        if rename_selected {
            self.history_rename = Some(String::new());
        }
        if self.history_rename.is_some() {
            let mut draft = self.history_rename.clone().unwrap_or_default();
            let mut commit = false;
            let mut cancel = false;
            egui::Window::new(t.history_rename_title)
                .resizable(false)
                .collapsible(false)
                .show(ui.ctx(), |ui| {
                    ui.label(t.history_rename_hint);
                    let resp = ui.text_edit_singleline(&mut draft);
                    ui.horizontal(|ui| {
                        if ui::button(ui, p, t.ok).clicked() {
                            commit = true;
                        }
                        if ui::button(ui, p, t.key_cancel).clicked() {
                            cancel = true;
                        }
                    });
                    if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        commit = true;
                    }
                });
            if commit {
                self.rename_history_selected(&files, &draft);
                self.history_rename = None;
            }
            if cancel {
                self.history_rename = None;
            }
        }
    }

    /// Upload all ticked gallery images on a worker and copy every returned
    /// link to the clipboard (one per line). Reuses the single-upload config
    /// fallback so a fresh install with a Local backend still works.
    fn upload_history_selected(&mut self, files: &[HistoryFile]) {
        if self.batch_upload_rx.is_some() {
            self.toast(self.tr.tr.uploading, false);
            return;
        }
        let paths: Vec<PathBuf> = files
            .iter()
            .filter(|f| self.history_selection.contains(&f.path))
            .map(|f| f.path.clone())
            .collect();
        if paths.is_empty() {
            return;
        }
        let mut cfg = self.config.upload.clone();
        if cfg.backend == crate::config::UploadBackend::Local
            && cfg.local.folder.as_os_str().is_empty()
        {
            cfg.local.folder = self.config.save_dir.join("uploaded");
        }
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let result = crate::upload::upload_paths(&paths, &cfg).map_err(|e| e.to_string());
            let _ = tx.send(result);
        });
        self.batch_upload_rx = Some(rx);
        self.toast(self.tr.tr.uploading, false);
    }

    /// Rename the ticked gallery files to `base_1.ext`, `base_2.ext`, …
    /// (in display order). After renaming, invalidate the scan cache and clear
    /// selection: every path-keyed cache (textures, OCR search index) is
    /// rebuilt from disk on the next frame, so no stale key survives.
    fn rename_history_selected(&mut self, files: &[HistoryFile], base: &str) {
        let stem = crate::naming::sanitize(base.trim());
        if stem.is_empty() {
            self.toast(self.tr.tr.pin_group_name_hint, true);
            return;
        }
        let chosen: Vec<&PathBuf> = files
            .iter()
            .filter(|f| self.history_selection.contains(&f.path))
            .map(|f| &f.path)
            .collect();
        let mut renamed = 0usize;
        for (i, path) in chosen.iter().enumerate() {
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("png")
                .to_string();
            let target = path.with_file_name(format!("{stem}_{}.{ext}", i + 1));
            if target == **path {
                continue;
            }
            if target.exists() {
                continue; // never overwrite an existing capture
            }
            if std::fs::rename(path, &target).is_ok() {
                self.forget_hist_texture(path);
                renamed += 1;
            }
        }
        self.history_scan = None;
        self.history_selection.clear();
        self.history_delete_armed = false;
        self.toast(
            format!("{}: {}", self.tr.tr.history_rename_title, renamed),
            false,
        );
    }

    /// Collect the ticked gallery items (newest-first, matching the grid) and
    /// write them to a PDF the user picks with a save dialog. The file dialog
    /// must stay on the UI thread, but decoding + PDF assembly runs on a worker
    /// so a batch of 4K / stitched captures cannot freeze the window.
    fn export_history_pdf(&mut self, files: &[HistoryFile]) {
        let t = self.tr.tr;
        if self.pdf_rx.is_some() {
            self.toast(t.history_export_busy, false);
            return;
        }
        let chosen: Vec<PathBuf> = files
            .iter()
            .filter(|f| self.history_selection.contains(&f.path))
            .map(|f| f.path.clone())
            .collect();
        if chosen.is_empty() {
            return;
        }
        let Some(out) = rfd::FileDialog::new()
            .add_filter("PDF", &["pdf"])
            .set_file_name("pinsight-export.pdf")
            .save_file()
        else {
            return;
        };
        let count = chosen.len();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let res = crate::pdf::export_paths(&chosen, &out)
                .map(|()| count)
                .map_err(|err| err.to_string());
            let _ = tx.send(res);
        });
        self.pdf_rx = Some(rx);
    }

    /// Report a finished background PDF export.
    fn poll_pdf(&mut self, ctx: &egui::Context) {
        let Some(rx) = self.pdf_rx.as_ref() else {
            return;
        };
        match rx.try_recv() {
            Ok(Ok(count)) => {
                self.toast(format!("{} {}", count, self.tr.tr.history_exported), false);
                self.pdf_rx = None;
            }
            Ok(Err(err)) => {
                self.toast(format!("{}: {err}", self.tr.tr.history_export_pdf), true);
                self.pdf_rx = None;
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {
                // The worker cannot wake egui itself; keep polling at a short
                // cadence so the toast appears promptly when it finishes.
                ctx.request_repaint_after(std::time::Duration::from_millis(120));
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.pdf_rx = None;
            }
        }
    }

    /// Small selection tick drawn over a gallery tile's top-left corner.
    /// Paint the hover-only quick actions in a gallery tile's top-right corner
    /// and report which one the pointer is over, so the click handler can act
    /// on it. They are painted (not allocated as widgets) to keep the tile one
    /// click target — the same reason the selection tick is carved out.
    fn draw_tile_quick_actions(ui: &egui::Ui, p: &Palette, tile: egui::Rect) -> TileQuick {
        const SIZE: f32 = 26.0;
        const GAP: f32 = 4.0;
        let pointer = ui.input(|i| i.pointer.hover_pos());
        // Right-to-left: delete outermost, pin beside it.
        let delete = egui::Rect::from_min_size(
            egui::pos2(tile.right() - SIZE - 4.0, tile.top() + 4.0),
            egui::vec2(SIZE, SIZE),
        );
        let pin = egui::Rect::from_min_size(
            egui::pos2(delete.left() - SIZE - GAP, tile.top() + 4.0),
            egui::vec2(SIZE, SIZE),
        );
        let mut hit = TileQuick::None;
        for (rect, icon, action) in [
            (pin, Icon::Pin, TileQuick::Pin),
            (delete, Icon::Trash, TileQuick::Delete),
        ] {
            // The button under the pointer lights up in the accent colour, so
            // a click can never land on the wrong one of two 26 px targets.
            let hot = pointer.is_some_and(|pos| rect.contains(pos));
            if hot {
                hit = action;
            }
            let fill = if hot {
                p.accent
            } else {
                egui::Color32::from_black_alpha(160)
            };
            ui.painter().rect_filled(rect, 7.0, fill);
            let color = if hot {
                p.on_accent
            } else {
                egui::Color32::WHITE
            };
            ui::paint_icon(ui.painter(), rect.shrink(6.5), icon, color, 1.9);
        }
        hit
    }

    fn draw_checkbox(ui: &mut egui::Ui, p: &Palette, rect: egui::Rect, selected: bool) {
        let painter = ui.painter();
        let fill = if selected {
            p.accent
        } else {
            egui::Color32::from_rgba_unmultiplied(255, 255, 255, 200)
        };
        painter.rect_filled(rect, 5.0, fill);
        painter.rect_stroke(
            rect,
            5.0,
            egui::Stroke::new(1.0, p.stroke),
            egui::StrokeKind::Inside,
        );
        if selected {
            // White check mark.
            let c = rect.center();
            let s = rect.width().min(rect.height());
            let a = egui::pos2(c.x - s * 0.28, c.y + s * 0.02);
            let b = egui::pos2(c.x - s * 0.08, c.y + s * 0.22);
            let d = egui::pos2(c.x + s * 0.30, c.y - s * 0.24);
            painter.line_segment([a, b], egui::Stroke::new(s * 0.16, p.on_accent));
            painter.line_segment([b, d], egui::Stroke::new(s * 0.16, p.on_accent));
        }
    }

    fn scan_history(&mut self) -> Vec<HistoryFile> {
        if let Some((at, files)) = &self.history_scan {
            if at.elapsed() < Duration::from_secs(1) {
                return files.clone();
            }
        }
        let Ok(dir) = std::fs::read_dir(&self.config.save_dir) else {
            return Vec::new();
        };
        let mut out: Vec<HistoryFile> = dir
            .flatten()
            .filter_map(|entry| {
                let path = entry.path();
                let ext = path.extension()?.to_str()?.to_ascii_lowercase();
                if !matches!(
                    ext.as_str(),
                    "png" | "jpg" | "jpeg" | "webp" | "bmp" | "tif" | "tiff" | "gif"
                ) {
                    return None;
                }
                let modified = entry.metadata().ok()?.modified().ok()?;
                Some(HistoryFile { path, modified })
            })
            .collect();
        out.sort_by_key(|a| std::cmp::Reverse(a.modified));
        out.truncate(240);
        self.history_scan = Some((Instant::now(), out.clone()));
        out
    }

    /// Drop one gallery thumbnail from both the GPU cache and its LRU order.
    fn forget_hist_texture(&mut self, path: &std::path::Path) {
        let key = format!("hist-{}", path.display());
        self.textures.remove(&key);
        self.hist_texture_order.retain(|k| k != &key);
    }

    fn history_texture(
        &mut self,
        ctx: &egui::Context,
        path: &std::path::Path,
    ) -> Option<egui::TextureHandle> {
        let key = format!("hist-{}", path.display());
        if let Some(tex) = self.textures.get(&key) {
            return Some(tex.clone());
        }
        let img = image::open(path).ok()?.thumbnail(168, 112).to_rgba8();
        let color = egui::ColorImage::from_rgba_unmultiplied(
            [img.width() as usize, img.height() as usize],
            img.as_raw(),
        );
        let tex = ctx.load_texture(key.clone(), color, egui::TextureOptions::LINEAR);
        self.textures.insert(key.clone(), tex.clone());
        self.hist_texture_order.push_back(key);
        // Keep at most 256 gallery thumbnails (≈ 20 MB of RGBA at 168×112).
        // Evict least-recently *inserted*; a scrolled-back image is simply
        // decoded again, which is cheap for a 168 px JPEG/PNG.
        const MAX_HIST_TEXTURES: usize = 256;
        while self.hist_texture_order.len() > MAX_HIST_TEXTURES {
            if let Some(old) = self.hist_texture_order.pop_front() {
                self.textures.remove(&old);
            }
        }
        Some(tex)
    }

    /// Delete captures from the gallery — into the trash, not into oblivion.
    ///
    /// Every delete is reversible for as long as the toast is on screen: the
    /// files land in `data_dir/trash` and the toast offers "Undo". This is
    /// what Gmail does with a bulk delete and what every file manager does
    /// with the recycle bin; a screenshot tool that destroys 40 files on one
    /// misclick is not one a user can trust.
    fn delete_captures(&mut self, paths: &[PathBuf]) {
        let t = self.tr.tr;
        if paths.is_empty() {
            return;
        }
        let bin = crate::trash::dir();
        let mut moved: Vec<(PathBuf, PathBuf)> = Vec::new();
        let mut failed = 0usize;
        for path in paths {
            match crate::trash::move_to_trash(path, &bin) {
                Ok(trashed) => {
                    self.forget_hist_texture(path);
                    // The last capture card points at a file that no longer
                    // exists; drop the reference instead of a dead thumbnail.
                    if self.last_saved.as_deref() == Some(path.as_path()) {
                        self.last_saved = None;
                    }
                    moved.push((trashed, path.clone()));
                }
                Err(err) => {
                    tracing::warn!(%err, path = %path.display(), "could not move capture to trash");
                    failed += 1;
                }
            }
        }
        // Drop the cached listing so the grid reflects the deletion at once.
        self.history_scan = None;
        let removed = moved.len();
        if removed == 0 {
            // Nothing moved, so there is nothing to undo: say what failed.
            self.toast(
                format!("{}: {}", t.history_delete, t.history_delete_failed),
                true,
            );
            return;
        }
        let text = if failed == 0 {
            format!("{} {}", removed, t.history_deleted)
        } else {
            format!(
                "{} {} · {} {}",
                removed, t.history_deleted, failed, t.history_delete_failed
            )
        };
        // Undo is offered whenever anything moved: on a partial failure those
        // are exactly the files the user might want back.
        self.toast_undoable(text, ToastUndo { files: moved }, failed > 0);
    }

    /// Put every file from the last delete back where it was. Returns how
    /// many actually made it back.
    fn undo_delete(&mut self, undo: ToastUndo) -> usize {
        let mut restored = 0usize;
        for (trashed, original) in &undo.files {
            match crate::trash::restore(trashed, original) {
                Ok(_) => restored += 1,
                Err(err) => {
                    tracing::warn!(%err, path = %original.display(), "could not restore capture");
                }
            }
        }
        // The gallery cache was dropped on delete; make sure the next frame
        // sees the restored files.
        self.history_scan = None;
        restored
    }

    fn pin_history_file(&mut self, path: &std::path::Path) {
        match image::open(path) {
            Ok(img) => {
                let image = Arc::new(img.to_rgba8());
                self.last_image = Some(image.clone());
                self.push_history(&image);
                self.add_pin((*image).clone(), None);
            }
            Err(err) => self.toast(format!("{}: {err}", self.tr.tr.capture_failed), true),
        }
    }

    /// Load a saved screenshot straight back into the annotation editor, so a
    /// past capture can be re-annotated without taking a new one. Reuses the
    /// normal overlay finish path (Copy / Pin / Save / Upload).
    fn edit_history_file(&mut self, path: &std::path::Path, ctx: &egui::Context) {
        let Ok(img) = image::open(path).map(|img| img.to_rgba8()) else {
            self.toast(self.tr.tr.capture_failed, true);
            return;
        };
        if img.width() == 0 || img.height() == 0 {
            self.toast(self.tr.tr.capture_failed, true);
            return;
        }
        // Synthetic monitor covering exactly the image. A reserved id avoids
        // colliding with a real display's overlay viewport id.
        let synthetic = crate::capture::MonitorInfo {
            id: u32::MAX,
            name: "history-edit".into(),
            rect: crate::util::PhysRect {
                x: 0,
                y: 0,
                w: img.width(),
                h: img.height(),
            },
            scale: 1.0,
            primary: false,
        };
        let palette = match self.config.theme {
            ThemeMode::Light => Palette::for_theme(
                egui::Theme::Light,
                self.config.accent,
                self.config.accent_custom,
            ),
            ThemeMode::Dark => Palette::for_theme(
                egui::Theme::Dark,
                self.config.accent,
                self.config.accent_custom,
            ),
            ThemeMode::System => {
                Palette::for_theme(ctx.theme(), self.config.accent, self.config.accent_custom)
            }
        };
        let mut session = CaptureSession::new(synthetic, img, Intent::Copy, self.tr.tr, palette);
        session.prefs = crate::overlay::OverlayPrefs {
            border_width: self.config.capture_border_width,
            mask_alpha: self.config.capture_mask_alpha,
            mask_color: self.config.capture_mask_color,
            anchors: self.config.capture_anchors,
            anchor_color: self.config.capture_anchor_color,
            crosshair: self.config.capture_crosshair,
            hints: self.config.capture_hints,
            esc_confirm: self.config.capture_esc_confirm,
            double_click: self.config.capture_double_click,
            middle_click: self.config.capture_middle_click,
            keys: self.config.app_keys.clone(),
            magnifier: self.config.capture_magnifier,
            magnifier_size: self.config.capture_magnifier_size,
            color_format: self.config.color_format,
            translate: self.config.translate.clone(),
            translate_proxy: crate::update::proxy_url(&self.config),
            ocr_export_dir: self.config.save_dir.clone(),
            upload_enabled: self.config.upload.enabled,
            ai: self.config.ai.clone(),
            ai_proxy: crate::update::proxy_url(&self.config),
        };
        // Open straight onto the whole image — no extra selection step.
        session.selection = Some(crate::annotate::ImgRect::from_min_size(
            0.0,
            0.0,
            session.image.width() as f32,
            session.image.height() as f32,
        ));
        self.capture = Some(session);
    }

    /// Open the last capture in the overlay editor so user can annotate/OCR/translate/upload.
    /// Open the last capture in the editor, optionally kicking off OCR or
    /// OCR→translate straight away (the Action Bar's "extract text" and
    /// "translate" buttons: one click, no second click inside the editor).
    fn edit_last_with(&mut self, ctx: &egui::Context, mode: LastEdit) {
        let Some(image) = self.last_image.clone() else {
            self.toast(self.tr.tr.nothing_to_save, true);
            return;
        };
        if self.capture.is_some() {
            self.toast(self.tr.tr.capture_in_progress, true);
            return;
        }
        self.park_root(ctx);
        let img = (*image).clone();
        let synthetic = crate::capture::MonitorInfo {
            id: u32::MAX,
            name: "last-edit".into(),
            rect: crate::util::PhysRect {
                x: 0,
                y: 0,
                w: img.width(),
                h: img.height(),
            },
            scale: 1.0,
            primary: false,
        };
        let palette = match self.config.theme {
            ThemeMode::Light => Palette::for_theme(
                egui::Theme::Light,
                self.config.accent,
                self.config.accent_custom,
            ),
            ThemeMode::Dark => Palette::for_theme(
                egui::Theme::Dark,
                self.config.accent,
                self.config.accent_custom,
            ),
            ThemeMode::System => {
                Palette::for_theme(ctx.theme(), self.config.accent, self.config.accent_custom)
            }
        };
        let mut session = CaptureSession::new(synthetic, img, Intent::Copy, self.tr.tr, palette);
        session.prefs = crate::overlay::OverlayPrefs {
            border_width: self.config.capture_border_width,
            mask_alpha: self.config.capture_mask_alpha,
            mask_color: self.config.capture_mask_color,
            anchors: self.config.capture_anchors,
            anchor_color: self.config.capture_anchor_color,
            crosshair: self.config.capture_crosshair,
            hints: self.config.capture_hints,
            esc_confirm: self.config.capture_esc_confirm,
            double_click: self.config.capture_double_click,
            middle_click: self.config.capture_middle_click,
            keys: self.config.app_keys.clone(),
            magnifier: self.config.capture_magnifier,
            magnifier_size: self.config.capture_magnifier_size,
            color_format: self.config.color_format,
            translate: self.config.translate.clone(),
            translate_proxy: crate::update::proxy_url(&self.config),
            ocr_export_dir: self.config.save_dir.clone(),
            upload_enabled: self.config.upload.enabled,
            ai: self.config.ai.clone(),
            ai_proxy: crate::update::proxy_url(&self.config),
        };
        session.selection = Some(crate::annotate::ImgRect::from_min_size(
            0.0,
            0.0,
            session.image.width() as f32,
            session.image.height() as f32,
        ));
        match mode {
            LastEdit::Annotate => {}
            LastEdit::Ocr => session.request_ocr(),
            LastEdit::Translate => session.request_translate(),
            LastEdit::Ai => session.request_ai(),
        }
        self.capture = Some(session);
    }

    /// Home page: one hero action (capture a region), grouped secondary tiles,
    /// the last capture with the shared Action Bar, and the running-job card.
    ///
    /// Every action that existed before is still reachable — the rework only
    /// changes what is loudest, not what is available.
    fn capture_page(&mut self, ui: &mut egui::Ui, p: &Palette) {
        let t = self.tr.tr;
        let ctx = ui.ctx().clone();
        self.page_header(ui, p, t.capture_title, t.capture_subtitle);

        // One place for the capabilities that are not ready. Normal state is
        // intentionally collapsed (no noise); only anomalies show, each with
        // a one-click route to the settings that fixes it. Hotkey failures
        // get their own louder card below because they break the main path.
        self.status_band(ui, p);

        // Hotkey conflicts outrank everything: a shortcut that did not register
        // means the product's main path is broken, so it belongs above the fold
        // rather than in a 26 px status bar.
        if !self.hotkeys.failures.is_empty() {
            ui::card(ui, p, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(format!("! {}", self.hotkey_failure_message()))
                            .size(ui::scaled(ui, 12.5))
                            .color(p.warn),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button(t.go_settings).clicked() {
                            self.page = Page::Settings;
                            self.config.settings_tab = config::SettingsTab::Controls;
                        }
                    });
                });
            });
            ui.add_space(10.0);
        }

        egui::ScrollArea::vertical()
            .id_salt("pinsight-capture-scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let hk = self.config.hotkeys.clone();
                let recording = self.record_job.is_some();

                // ---- hero: the one primary action ----------------------
                if ui::hero_action(
                    ui,
                    p,
                    Icon::Crop,
                    t.act_area_title,
                    t.act_area_desc,
                    &hk.capture_area,
                )
                .clicked()
                {
                    self.begin_area(Intent::Copy, &ctx);
                }
                ui.add_space(14.0);

                // ---- recent results: up to three, before the tool grid ----
                // The home page is a workbench, not a bare action list: the
                // last three captures are the "what did I just do" feedback
                // that makes the first screen feel alive. The full gallery
                // stays on the History page.
                self.recent_strip(ui, p, &ctx);
                ui.add_space(14.0);

                // ---- secondary tiles, grouped by job -------------------
                // Even counts per group (6 + 2) so no group ever ends on an
                // orphan card — the old 7-tile flat grid always did.
                let mut clicked: Option<TileAction> = None;
                let start_specs: [(Icon, &'static str, &'static str, String, TileAction); 6] = [
                    (
                        Icon::Monitor,
                        t.act_full_title,
                        t.act_full_desc,
                        hk.capture_full.clone(),
                        TileAction::CaptureFull,
                    ),
                    (
                        Icon::Scroll,
                        t.act_long_title,
                        t.act_long_desc,
                        hk.long_capture.clone(),
                        TileAction::LongShot,
                    ),
                    (
                        Icon::Record,
                        if recording {
                            t.stop_recording
                        } else {
                            t.act_record_title
                        },
                        t.act_record_desc,
                        hk.record.clone(),
                        TileAction::Record,
                    ),
                    (
                        Icon::Image,
                        t.act_window_title,
                        t.act_window_desc,
                        String::new(),
                        TileAction::WindowPicker,
                    ),
                    (
                        Icon::Type,
                        t.act_selection_title,
                        t.act_selection_desc,
                        hk.capture_selection.clone(),
                        TileAction::CaptureSelection,
                    ),
                    (
                        Icon::Copy,
                        t.act_repeat_title,
                        t.act_repeat_desc,
                        hk.repeat_capture.clone(),
                        TileAction::RepeatArea,
                    ),
                ];
                let tool_specs: [(Icon, &'static str, &'static str, String, TileAction); 2] = [
                    (
                        Icon::Pin,
                        t.act_pin_title,
                        t.act_pin_desc,
                        hk.pin_clipboard.clone(),
                        TileAction::PinClipboard,
                    ),
                    (
                        Icon::Cursor,
                        t.act_control_title,
                        t.act_control_desc,
                        hk.capture_control.clone(),
                        TileAction::CaptureControl,
                    ),
                ];
                for (header_icon, title, specs) in [
                    (Icon::Info, t.home_group_start, &start_specs[..]),
                    (Icon::Palette, t.home_group_tools, &tool_specs[..]),
                ] {
                    ui::section_header(ui, p, header_icon, title);
                    let gap = 12.0;
                    let tile_w = ((ui.available_width() - gap) / 2.0).max(180.0);
                    let mut rows = specs.chunks(2).peekable();
                    while let Some(chunk) = rows.next() {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = gap;
                            for (icon, title, desc, shortcut, action) in chunk {
                                ui.allocate_ui(
                                    egui::vec2(tile_w, ui::action_tile_height(ui)),
                                    |ui| {
                                        ui.set_width(tile_w);
                                        if ui::action_tile(
                                            ui, p, *icon, title, desc, shortcut, false,
                                        )
                                        .clicked()
                                        {
                                            clicked = Some(*action);
                                        }
                                    },
                                );
                            }
                        });
                        if rows.peek().is_some() {
                            ui.add_space(gap);
                        }
                    }
                    ui.add_space(14.0);
                }

                if let Some(action) = clicked {
                    match action {
                        TileAction::CaptureFull => self.begin_full_copy(&ctx),
                        TileAction::CaptureSelection => self.capture_selection(&ctx),
                        TileAction::RepeatArea => self.repeat_capture(RepeatAction::Copy, &ctx),
                        TileAction::PinClipboard => self.pin_clipboard(),
                        TileAction::LongShot => self.begin_area(Intent::LongShot, &ctx),
                        TileAction::Record => {
                            if let Some(job) = &self.record_job {
                                job.stop();
                                self.toast(self.tr.tr.stopping_recording, false);
                            } else {
                                self.begin_area(Intent::Record, &ctx);
                            }
                        }
                        TileAction::CaptureControl => self.start_pending(AreaJob::Control, &ctx),
                        TileAction::WindowPicker => {
                            self.window_picker = Some(capture::list_windows())
                        }
                    }
                }

                // Onboarding lives below the tiles so it can never cover the
                // one primary action — a first-run hint that hides the hero
                // defeats its own purpose.
                if self.config.ui_prefs.home_layout_v2 && !self.config.ui_prefs.onboarding_done {
                    ui.add_space(4.0);
                    self.onboarding_card(ui, p);
                    ui.add_space(10.0);
                }

                self.running_jobs_card(ui, p);
                self.last_capture_card(ui, p);
            });
    }

    /// Up to three most-recent saved captures, as a compact thumbnail row.
    ///
    /// Keeps the home page result-oriented: the primary action and its recent
    /// outputs are visible without opening the full History gallery. Clicking
    /// a thumbnail opens it in the annotator.
    fn recent_strip(&mut self, ui: &mut egui::Ui, p: &Palette, ctx: &egui::Context) {
        let t = self.tr.tr;
        let files = self.scan_history();
        if files.is_empty() {
            return;
        }
        ui::section_header(ui, p, Icon::Image, t.recent_title);
        let gap = 12.0;
        let count = files.len().min(3);
        let cell =
            ((ui.available_width() - gap * (count - 1) as f32) / count as f32).clamp(120.0, 260.0);
        let mut to_edit: Option<std::path::PathBuf> = None;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for f in files.iter().take(count) {
                let Some(tex) = self.history_texture(ctx, &f.path) else {
                    continue;
                };
                let h = cell * 0.62;
                let (rect, resp) =
                    ui.allocate_exact_size(egui::vec2(cell, h), egui::Sense::click());
                ui::paint_thumbnail(ui.painter(), rect, &tex, p);
                let clicked = resp.clicked();
                let name = f
                    .path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("")
                    .to_string();
                resp.on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(name);
                if clicked {
                    to_edit = Some(f.path.clone());
                }
            }
        });
        if let Some(path) = to_edit {
            self.edit_history_file(&path, ctx);
        }
        ui.add_space(4.0);
    }

    /// First-run checklist: says what to do, in order, and gets out of the way
    /// for good once dismissed.
    fn onboarding_card(&mut self, ui: &mut egui::Ui, p: &Palette) {
        let t = self.tr.tr;
        ui::card(ui, p, |ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(t.onboard_title).strong().color(p.text));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button(t.onboard_dismiss).clicked() {
                        self.config.ui_prefs.onboarding_done = true;
                        let _ = self.config.save();
                    }
                });
            });
            ui.add_space(6.0);
            let key = if self.config.hotkeys.capture_area.is_empty() {
                "Ctrl+Shift+A".to_string()
            } else {
                self.config.hotkeys.capture_area.clone()
            };
            ui::step_row(ui, p, 1, &t.onboard_step1.replace("{key}", &key));
            ui::step_row(ui, p, 2, t.onboard_step2);
            ui::step_row(ui, p, 3, t.onboard_step3);
        });
    }

    /// Collapsed-by-default capability strip on the home page. Only shows
    /// things that are off, so a fresh, fully configured profile sees nothing.
    fn status_band(&mut self, ui: &mut egui::Ui, p: &Palette) {
        let t = self.tr.tr;
        let ai_off = !self.config.ai.is_configured();
        let upload_off = !self.config.upload.enabled;
        let mcp_off = !self.mcp_active();
        if !ai_off && !upload_off && !mcp_off {
            return;
        }
        // A quiet, single-line strip instead of a full card. Capabilities that
        // are off are informational — they must not push the one primary
        // action (the capture hero) below the fold. Everything that *is* a
        // problem (hotkey conflicts) already gets its own loud card.
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
            ui.label(
                egui::RichText::new(t.status_band_title)
                    .size(ui::scaled(ui, 11.5))
                    .color(p.text_weak),
            );
            if mcp_off {
                ui::pill(ui, p, t.mcp_off, p.text_weak);
            }
            if ai_off {
                ui::pill(ui, p, t.status_ai_off, p.text_weak);
            }
            if upload_off {
                ui::pill(ui, p, t.status_upload_off, p.text_weak);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui::link_button(ui, p, Icon::Settings, t.go_settings).clicked() {
                    self.page = Page::Settings;
                    self.settings_tab = SettingsTab::Ai;
                    self.config.settings_tab = SettingsTab::Ai;
                    let _ = self.config.save();
                }
            });
        });
        ui.add_space(10.0);
    }

    /// Recording and scroll-capture progress, when either job is running.
    fn running_jobs_card(&mut self, ui: &mut egui::Ui, p: &Palette) {
        if self.record_job.is_none() && self.long_job.is_none() {
            return;
        }
        let t = self.tr.tr;
        ui::section_header(ui, p, Icon::Info, t.activity_title);
        ui::card(ui, p, |ui| {
            let mut stop_record = false;
            if let Some(job) = &self.record_job {
                ui.horizontal(|ui| {
                    let (dot, _) =
                        ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
                    ui.painter().circle_filled(dot.center(), 4.0, p.danger);
                    // Result-oriented duration, not a raw frame count.
                    ui.label(
                        egui::RichText::new(
                            t.record_duration
                                .replace(
                                    "{secs}",
                                    &format!("{:.0}", job.started.elapsed().as_secs_f32()),
                                )
                                .replace("{frames}", &job.frames.to_string()),
                        )
                        .color(p.text),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui::button(ui, p, t.stop_recording).clicked() {
                            stop_record = true;
                        }
                    });
                });
                ui.label(
                    egui::RichText::new(job.path.display().to_string())
                        .size(ui::scaled(ui, 11.0))
                        .color(p.text_weak),
                );
            }
            if let Some(job) = &self.long_job {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(
                        egui::RichText::new(format!(
                            "{} · {} · {} px",
                            t.long_running, t.long_esc_hint, job.height
                        ))
                        .color(p.text),
                    );
                });
            }
            if stop_record {
                if let Some(job) = &self.record_job {
                    job.stop();
                    self.toast(t.stopping_recording, false);
                }
            }
        });
        ui.add_space(16.0);
    }

    /// The last capture: thumbnail, when it happened, and the shared Action Bar.
    fn last_capture_card(&mut self, ui: &mut egui::Ui, p: &Palette) {
        let t = self.tr.tr;
        let ctx = ui.ctx().clone();
        ui::section_header(ui, p, Icon::Layers, t.recent_title);
        ui::card(ui, p, |ui| {
            let Some(image) = self.last_image.clone() else {
                // Empty state: say what to press and let it be clicked, instead
                // of only describing the shortcut in grey text.
                ui::hint_row(ui, p, Icon::Crop, t.recent_empty);
                ui.add_space(8.0);
                if ui::primary_button(ui, p, t.act_area_title).clicked() {
                    self.begin_area(Intent::Copy, &ctx);
                }
                return;
            };
            let width = ui.available_width();
            let thumb_h = (width * 0.24).clamp(110.0, 200.0);
            let (rect, _) =
                ui.allocate_exact_size(egui::vec2(width, thumb_h), egui::Sense::hover());
            let texture = self.texture_for(ui.ctx(), "last", &image);
            ui::paint_thumbnail(ui.painter(), rect, &texture, p);

            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(format!("{}×{}", image.width(), image.height()))
                        .monospace()
                        .size(ui::scaled(ui, 11.5))
                        .color(p.text_weak),
                );
                if let Some(at) = self.last_capture_at {
                    ui.label(
                        egui::RichText::new(format!("· {}", relative_age(at.elapsed(), t)))
                            .size(ui::scaled(ui, 11.0))
                            .color(p.text_weak),
                    );
                }
                if let Some(path) = self.last_saved.clone() {
                    // Was a bare English "path" button in every language. It is
                    // now an icon with a localised tooltip, matching the other
                    // icon affordances on the page.
                    let copy = ui::icon_button(ui, p, Icon::Copy, false, t.copy_path);
                    if copy.clicked() {
                        if let Ok(mut clipboard) = arboard::Clipboard::new() {
                            let _ = clipboard.set_text(path.display().to_string());
                            self.toast(self.tr.tr.copied, false);
                        }
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui::icon_button(ui, p, Icon::Close, false, t.hist_dismiss).clicked() {
                        self.last_image = None;
                        self.last_saved = None;
                        self.last_capture_at = None;
                    }
                });
            });

            ui.add_space(6.0);
            let state = ui::ActionBarState {
                can_edit: true,
                can_ocr: crate::ocr::available(),
                can_translate: crate::ocr::available() && self.config.translate.is_configured(),
                can_upload: self.config.upload.enabled,
                uploading: self.upload_rx.is_some(),
                can_ai: self.config.ai.is_configured(),
                ai_reason: self.ai_blocked_reason(),
            };
            if let Some(action) = ui::action_bar(ui, p, &state, t) {
                // A dimmed pill for something not configured yet is still
                // clickable: take the user to the settings slice that fixes it
                // instead of leaving a hover tooltip as the only explanation.
                let ready = match action {
                    ui::Action::Ocr => state.can_ocr,
                    ui::Action::Translate => state.can_translate,
                    ui::Action::Ai => state.can_ai,
                    ui::Action::Upload => state.can_upload && !state.uploading,
                    _ => true,
                };
                if !ready {
                    if let Some(tab) = action.settings_tab(&state) {
                        self.page = Page::Settings;
                        self.settings_tab = tab;
                        self.config.settings_tab = tab;
                        let _ = self.config.save();
                    }
                } else {
                    match action {
                        ui::Action::Copy => self.copy_last(),
                        ui::Action::Save => self.save_last(),
                        ui::Action::Pin => {
                            let image = (*image).clone();
                            self.add_pin(image, None);
                            self.toast(self.tr.tr.pinned, false);
                        }
                        ui::Action::Edit => self.edit_last_with(&ctx, LastEdit::Annotate),
                        ui::Action::Ocr => self.edit_last_with(&ctx, LastEdit::Ocr),
                        ui::Action::Translate => self.edit_last_with(&ctx, LastEdit::Translate),
                        ui::Action::Ai => self.edit_last_with(&ctx, LastEdit::Ai),
                        ui::Action::Upload => self.upload_last(),
                        ui::Action::More => self.action_more_open = !self.action_more_open,
                        ui::Action::OpenFolder => {
                            if let Some(path) = self.last_saved.clone() {
                                crate::update::reveal(&path);
                            } else {
                                util::open_path(&self.config.save_dir);
                            }
                        }
                    }
                }
            }

            // Secondary actions live behind "More" so the primary row stays at
            // eight high-frequency pills (same set and order as the overlay).
            if self.action_more_open {
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(5.0, 6.0);
                    for (action, enabled, reason) in ui::more_actions(&state) {
                        let (icon, label) = ui::action_spec(action, t);
                        let enabled = enabled
                            && (action != ui::Action::OpenFolder || self.last_saved.is_some());
                        let reason = if action == ui::Action::OpenFolder && !enabled {
                            t.open_folder_unsaved
                        } else {
                            reason
                        };
                        if ui::action_button_dimmed(
                            ui, p, icon, label, false, enabled, !enabled, reason,
                        )
                        .clicked()
                        {
                            self.action_more_open = false;
                            match action {
                                ui::Action::Edit => self.edit_last_with(&ctx, LastEdit::Annotate),
                                ui::Action::OpenFolder => {
                                    if let Some(path) = self.last_saved.clone() {
                                        crate::update::reveal(&path);
                                    }
                                }
                                _ => {}
                            }
                        }
                    }
                });
            }

            if let Some(path) = self.last_saved.clone() {
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new(path.display().to_string())
                        .size(ui::scaled(ui, 11.0))
                        .color(p.text_weak),
                );
            }
        });
    }

    fn pins_page(&mut self, ui: &mut egui::Ui, p: &Palette) {
        let t = self.tr.tr;
        let ctx = ui.ctx().clone();
        self.page_header(ui, p, t.pins_title, t.pins_subtitle);

        if self.group_count(self.active_group) == 0 {
            ui::card(ui, p, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(28.0);
                    let (rect, _) =
                        ui.allocate_exact_size(egui::vec2(52.0, 52.0), egui::Sense::hover());
                    ui.painter().rect_filled(rect, 16.0, p.accent_soft);
                    ui::paint_icon(ui.painter(), rect.shrink(13.0), Icon::Pin, p.accent, 1.8);
                    ui.add_space(12.0);
                    ui.label(
                        egui::RichText::new(t.pins_empty_title)
                            .size(ui::scaled(ui, 15.0))
                            .strong()
                            .color(p.text),
                    );
                    ui.add_space(2.0);
                    ui.label(
                        egui::RichText::new(t.pins_empty_desc)
                            .size(ui::scaled(ui, 12.0))
                            .color(p.text_weak),
                    );
                    ui.add_space(28.0);
                });
            });
            ui.add_space(10.0);
            // The group card must be reachable with zero pins: binding a group
            // hotkey or renaming is exactly what happens before the first pin.
            self.group_card(ui, p);
            return;
        }

        let shown = self.group_count(self.active_group);
        ui.horizontal(|ui| {
            ui::pill(ui, p, &format!("{} {}", shown, t.pins_title), p.accent);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui::link_button(ui, p, Icon::Trash, t.close_all).clicked() {
                    // Scoped to the group on screen: "close all" should never
                    // reach into a group the user is not looking at.
                    let closed: Vec<ClosedPin> = self
                        .pins
                        .iter()
                        .filter(|pin| pin.group == self.active_group)
                        .map(|pin| ClosedPin {
                            image: pin.image.clone(),
                            x: pin.x,
                            y: pin.y,
                            w: pin.width,
                            h: pin.height,
                            group: pin.group,
                        })
                        .collect();
                    for pin in self.pins.iter_mut() {
                        if pin.group == self.active_group {
                            pin.close();
                        }
                    }
                    self.pins.retain(|pin| pin.group != self.active_group);
                    for pin in closed {
                        self.push_closed_pin(pin);
                    }
                }
                let restore_label =
                    format!("{} ({})", t.pin_restore_action, self.closed_pins.len());
                if ui::link_button(ui, p, Icon::Reset, &restore_label).clicked() {
                    self.restore_closed_pin();
                }
            });
        });

        self.group_card(ui, p);
        ui.add_space(10.0);

        let gap = 12.0;
        let cell_w = ((ui.available_width() - gap) / 2.0).max(220.0);
        const CARD_H: f32 = 156.0;
        const PAD: f32 = 10.0;
        // The settings page owns the preview height.
        let thumb_h = self.config.pin_thumb.clamp(40, 160) as f32;
        const BTN: f32 = 28.0;

        // Snapshot what the UI needs so we can mutate `self` inside the loop.
        struct Row {
            id: u64,
            image: Arc<RgbaImage>,
            zoom: f32,
            passthrough: bool,
            group: u32,
        }
        let active = self.active_group;
        let rows: Vec<Row> = self
            .pins
            .iter()
            .filter(|pin| pin.group == active)
            .map(|pin| Row {
                id: pin.id,
                image: pin.image.clone(),
                zoom: pin.zoom,
                passthrough: pin.passthrough,
                group: pin.group,
            })
            .collect();

        let mut action: Option<(u64, PinAction)> = None;

        egui::ScrollArea::vertical()
            .id_salt("pinsight-pins-scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for chunk in rows.chunks(2) {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        for row in chunk {
                            // The card is painted by hand: mixing egui layouts for
                            // the preview, the metadata and the action row kept
                            // fighting over the available width.
                            let (rect, _) = ui.allocate_exact_size(
                                egui::vec2(cell_w, CARD_H),
                                egui::Sense::hover(),
                            );
                            if !ui.is_rect_visible(rect) {
                                continue;
                            }
                            let painter = ui.painter().clone();
                            let hovered = ui.rect_contains_pointer(rect);
                            painter.rect_filled(
                                rect,
                                14.0,
                                if hovered { p.card_hover } else { p.card },
                            );
                            painter.rect_stroke(
                                rect,
                                14.0,
                                egui::Stroke::new(
                                    1.0,
                                    if hovered {
                                        theme::with_alpha(p.accent, 160)
                                    } else {
                                        p.stroke
                                    },
                                ),
                                egui::StrokeKind::Inside,
                            );

                            let thumb = egui::Rect::from_min_size(
                                rect.min + egui::vec2(PAD, PAD),
                                egui::vec2(cell_w - PAD * 2.0, thumb_h),
                            );
                            let texture =
                                self.texture_for(&ctx, &format!("pin-{}", row.id), &row.image);
                            ui::paint_thumbnail(&painter, thumb, &texture, p);

                            // Clicking the preview raises that pin.
                            let focus = ui
                                .interact(
                                    thumb,
                                    ui.scope_id().with(("pin-thumb", row.id)),
                                    egui::Sense::click(),
                                )
                                .on_hover_cursor(egui::CursorIcon::PointingHand);
                            if focus.clicked() {
                                action = Some((row.id, PinAction::Focus));
                            }

                            let foot_y = thumb.bottom() + 20.0;
                            painter.text(
                                egui::pos2(thumb.left(), foot_y),
                                egui::Align2::LEFT_CENTER,
                                format!("#{}", row.id),
                                egui::FontId::monospace(11.5),
                                p.text,
                            );
                            let dims = format!("{}×{}", row.image.width(), row.image.height());
                            let dims_galley = painter.layout_no_wrap(
                                dims,
                                egui::FontId::proportional(11.0),
                                p.text_weak,
                            );
                            painter.galley(
                                egui::pos2(
                                    thumb.left() + 34.0,
                                    foot_y - dims_galley.size().y * 0.5,
                                ),
                                dims_galley,
                                p.text_weak,
                            );

                            let buttons: [(Icon, bool, &str, PinAction); 5] = [
                                (Icon::Focus, false, t.pin_focus, PinAction::Focus),
                                (
                                    Icon::Through,
                                    row.passthrough,
                                    t.pin_through,
                                    PinAction::Through,
                                ),
                                (Icon::Copy, false, t.pin_copy, PinAction::Copy),
                                (Icon::Close, false, t.pin_close, PinAction::Close),
                                (Icon::Layers, false, t.pin_group_move, PinAction::Group),
                            ];
                            let strip =
                                buttons.len() as f32 * BTN + (buttons.len() - 1) as f32 * 4.0;
                            let strip_x = rect.right() - PAD - strip;

                            let zoom = format!("{:.0}%", row.zoom * 100.0);
                            let zoom_galley = painter.layout_no_wrap(
                                zoom,
                                egui::FontId::monospace(11.0),
                                p.text_weak,
                            );
                            let zoom_x = strip_x - 10.0 - zoom_galley.size().x;
                            if zoom_x > thumb.left() + 90.0 {
                                painter.galley(
                                    egui::pos2(zoom_x, foot_y - zoom_galley.size().y * 0.5),
                                    zoom_galley,
                                    p.text_weak,
                                );
                            }

                            let mut bx = strip_x;
                            for (i, (icon, active, tip, act)) in buttons.into_iter().enumerate() {
                                let br = egui::Rect::from_min_size(
                                    egui::pos2(bx, rect.bottom() - PAD - BTN),
                                    egui::Vec2::splat(BTN),
                                );
                                let r = ui
                                    .interact(
                                        br,
                                        ui.scope_id().with(("pin-act", row.id, i)),
                                        egui::Sense::click(),
                                    )
                                    .on_hover_text(tip);
                                if matches!(act, PinAction::Group) {
                                    // A menu anchored on the button itself: no
                                    // extra state, and egui handles the
                                    // click-outside dismissal.
                                    let mut chosen = None;
                                    egui::Popup::menu(&r)
                                        .close_behavior(
                                            egui::PopupCloseBehavior::CloseOnClickOutside,
                                        )
                                        .show(|ui| {
                                            ui.set_min_width(140.0);
                                            for group in self.config.pin_groups.clone() {
                                                let label = format!(
                                                    "{} ({})",
                                                    self.group_name(group.id),
                                                    self.group_count(group.id)
                                                );
                                                if ui
                                                    .selectable_label(group.id == row.group, label)
                                                    .clicked()
                                                {
                                                    chosen = Some(group.id);
                                                }
                                            }
                                        });
                                    if let Some(target) = chosen {
                                        self.set_pin_group(row.id, target);
                                    }
                                    continue;
                                }
                                if active || r.hovered() {
                                    painter.rect_filled(
                                        br,
                                        8.0,
                                        if active { p.accent_soft } else { p.card_hover },
                                    );
                                }
                                let color = if active {
                                    p.accent
                                } else if r.hovered() {
                                    p.text
                                } else {
                                    p.text_weak
                                };
                                ui::paint_icon(&painter, br.shrink(7.0), icon, color, 1.9);
                                if r.clicked() {
                                    action = Some((row.id, act));
                                }
                                bx += BTN + 4.0;
                            }
                        }
                    });
                    ui.add_space(gap);
                }
            });

        if let Some((id, act)) = action {
            match act {
                PinAction::Focus => {
                    if let Some(pin) = self.pins.iter().find(|p| p.id == id) {
                        pin.focus();
                    }
                }
                PinAction::Through => {
                    if let Some(pin) = self.pins.iter_mut().find(|p| p.id == id) {
                        pin.toggle_passthrough();
                    }
                }
                PinAction::Copy => {
                    if let Some(pin) = self.pins.iter().find(|p| p.id == id) {
                        if let Ok(mut clipboard) = arboard::Clipboard::new() {
                            let _ = clipboard.set_image(util::to_arboard(&pin.image));
                        }
                        self.toast(self.tr.tr.copied, false);
                    }
                }
                PinAction::Close => {
                    if let Some(pin) = self.pins.iter_mut().find(|p| p.id == id) {
                        pin.close();
                    }
                    self.pins.retain(|p| p.id != id);
                    self.textures.remove(&format!("pin-{id}"));
                }
                // Handled inline: the popup performs the move itself.
                PinAction::Group => {}
            }
        }
    }

    fn settings_page(&mut self, ui: &mut egui::Ui, p: &Palette) {
        let t = self.tr.tr;
        self.page_header(ui, p, t.settings_title, t.settings_subtitle);

        // Two-section IA: the six tasks people touch daily sit together with
        // AI (moved up from position eight so it can actually be found), while
        // Updates / About are grouped as occasional system tasks. Matches the
        // grouped list pattern in macOS Settings and iOS.
        let common: [(SettingsTab, &str); 7] = [
            (SettingsTab::General, t.tab_general),
            (SettingsTab::Appearance, t.tab_appearance),
            (SettingsTab::Capture, t.tab_capture),
            (SettingsTab::Pins, t.tab_pins),
            (SettingsTab::Output, t.tab_output),
            (SettingsTab::Controls, t.tab_controls),
            (SettingsTab::Ai, t.tab_ai),
        ];
        let system: [(SettingsTab, &str); 2] = [
            (SettingsTab::Updates, t.tab_updates),
            (SettingsTab::About, t.tab_about),
        ];
        if let Some(tab) = ui::tabs_grouped(
            ui,
            p,
            self.settings_tab,
            &common,
            &system,
            t.settings_group_common,
            t.settings_group_system,
        ) {
            if tab != self.settings_tab {
                self.settings_tab = tab;
                // Remember the slice so the next launch opens here too.
                self.config.settings_tab = tab;
                let _ = self.config.save();
            }
            // Leaving the hotkeys tab must not leave a recorder dangling:
            // clear it and put the global bindings back (they were released
            // while the recorder was open).
            if self.recording_hotkey.is_some() {
                self.disarm_hotkey_recorder();
            }
        }
        ui.add_space(14.0);

        // Each settings tab scrolls on its own offset. Without a per-tab id the
        // ScrollArea is shared, so scrolling down in a long tab (e.g. AI) and
        // then switching to Updates opens the new tab scrolled down too — its
        // section header is cut off and the first rows look like clipped,
        // mis-indented text. A tab-bound salt gives every tab its own offset:
        // a tab opened for the first time starts at the top, and returning to
        // one you already read keeps *its* position instead of inheriting an
        // unrelated tab's scroll.
        egui::ScrollArea::vertical()
            .id_salt(("pinsight-settings-scroll", self.settings_tab))
            .auto_shrink([false, false])
            .show(ui, |ui| match self.settings_tab {
                SettingsTab::General => self.general_tab(ui, p),
                SettingsTab::Appearance => {
                    self.appearance_tab(ui, p);
                    ui.add_space(14.0);
                    self.background_tab(ui, p);
                }
                SettingsTab::Capture => self.capture_tab(ui, p),
                SettingsTab::Pins => self.pins_tab(ui, p),
                SettingsTab::Output => self.output_tab(ui, p),
                SettingsTab::Controls => self.controls_tab(ui, p),
                SettingsTab::Updates => self.updates_tab(ui, p),
                SettingsTab::Ai => self.ai_tab(ui, p),
                SettingsTab::About => self.about_tab(ui, p),
            });
        ui.add_space(12.0);
    }

    /// Theme, accent, language and typography.
    fn appearance_tab(&mut self, ui: &mut egui::Ui, p: &Palette) {
        let t = self.tr.tr;
        let ctx = ui.ctx().clone();
        ui::card(ui, p, |ui| {
            ui::section_header(ui, p, Icon::Palette, t.sec_appearance);
            ui.add_space(8.0);

            ui::field_row(ui, p, t.theme, |ui| {
                let options = [
                    (ThemeMode::System, t.theme_system),
                    (ThemeMode::Light, t.theme_light),
                    (ThemeMode::Dark, t.theme_dark),
                ];
                if let Some(mode) = ui::segmented(ui, p, self.config.theme, &options) {
                    self.config.theme = mode;
                    self.apply_theme(&ctx);
                }
            });

            ui::field_row(ui, p, t.liquid_glass, |ui| {
                let mut glass = self.config.ui_prefs.liquid_glass;
                if ui::toggle(ui, p, &mut glass).changed() {
                    self.config.ui_prefs.liquid_glass = glass;
                    self.apply_theme(&ctx);
                }
            });
            ui::field_row(ui, p, t.start_fullscreen, |ui| {
                let mut full = self.config.ui_prefs.start_fullscreen;
                if ui::toggle(ui, p, &mut full).changed() {
                    self.config.ui_prefs.start_fullscreen = full;
                    let _ = self.config.save();
                    ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(full));
                }
            });
            ui.horizontal(|ui| {
                ui.add_space(ui::field_label_width(ui.available_width()) + 8.0);
                ui.label(
                    egui::RichText::new(t.titlebar_hint)
                        .size(ui::scaled(ui, 11.0))
                        .color(p.text_weak),
                );
            });
            // The hint is a full-width caption, not part of the control column:
            // at large font sizes it used to overlap the row label and toggle.
            ui.horizontal(|ui| {
                ui.add_space(ui::field_label_width(ui.available_width()) + 8.0);
                ui.label(
                    egui::RichText::new(t.liquid_glass_hint)
                        .size(ui::scaled(ui, 11.0))
                        .color(p.text_weak),
                );
            });
            ui.horizontal(|ui| {
                ui.add_space(ui::field_label_width(ui.available_width()) + 8.0);
                ui.label(
                    egui::RichText::new(t.start_fullscreen_hint)
                        .size(ui::scaled(ui, 11.0))
                        .color(p.text_weak),
                );
            });

            ui::field_row(ui, p, t.accent, |ui| {
                let presets = [
                    (theme::Accent::Blue, t.accent_blue),
                    (theme::Accent::Violet, t.accent_violet),
                    (theme::Accent::Emerald, t.accent_emerald),
                    (theme::Accent::Amber, t.accent_amber),
                    (theme::Accent::Rose, t.accent_rose),
                    (theme::Accent::Cyan, t.accent_cyan),
                ];
                let mut items: Vec<(egui::Color32, bool, &str)> = presets
                    .iter()
                    .map(|(accent, name)| {
                        (
                            accent.resolve(self.config.accent_custom),
                            self.config.accent == *accent,
                            *name,
                        )
                    })
                    .collect();
                // The custom slot sits after the presets, like Snipaste.
                items.push((
                    theme::Accent::Custom.resolve(self.config.accent_custom),
                    self.config.accent == theme::Accent::Custom,
                    t.accent_custom,
                ));
                if let Some(index) = ui::swatch_row(ui, p, &items) {
                    if index < presets.len() {
                        self.config.accent = presets[index].0;
                        self.apply_theme(&ctx);
                    } else {
                        self.open_color_picker(crate::picker::ColorTarget::Accent);
                    }
                }
            });

            ui::field_row(ui, p, t.font_family, |ui| {
                // A real family list, like a font dialog: every installed
                // family, plus an "automatic" entry that follows the language.
                // The list is rebuilt only when the setting actually changes,
                // because enumerating the registry is not free.
                if self.font_families.is_none() {
                    self.font_families = Some(crate::fonts::families());
                }
                let families = self.font_families.as_deref().unwrap_or(&[]);
                let automatic = t.font_auto;
                let current = self
                    .config
                    .font_family
                    .clone()
                    .unwrap_or_else(|| automatic.to_string());
                let mut picked: Option<Option<String>> = None;
                egui::ComboBox::from_id_salt("pinsight-font")
                    .selected_text(current)
                    .width(220.0)
                    .show_ui(ui, |ui| {
                        if ui
                            .selectable_label(self.config.font_family.is_none(), automatic)
                            .clicked()
                        {
                            picked = Some(None);
                        }
                        for (family, _) in families {
                            let chosen = self.config.font_family.as_deref() == Some(family);
                            if ui.selectable_label(chosen, family.as_str()).clicked() {
                                picked = Some(Some(family.clone()));
                            }
                        }
                    });
                if let Some(family) = picked {
                    self.config.font_family = family;
                    let _ = self.config.save();
                    self.apply_fonts(&ctx);
                }
            });

            if self.config.font == FontKind::Custom {
                ui.add_space(6.0);
                ui::field_row(ui, p, "", |ui| {
                    // Right-aligned rows lay their children out right-to-left,
                    // so the *last* widget added ends up leftmost. The action
                    // buttons therefore come first here.
                    if ui::link_button(ui, p, Icon::Check, t.apply).clicked() {
                        self.config.font_path = non_empty_path(&self.font_path_draft);
                        let _ = self.config.save();
                        self.apply_fonts(&ctx);
                    }
                    ui.add(
                        egui::TextEdit::singleline(&mut self.font_path_draft)
                            .hint_text(t.font_path_hint)
                            .desired_width(220.0),
                    );
                });
            }

            ui::field_row(ui, p, t.font_size, |ui| {
                // Point sizes, the way a font dialog offers them. 9 pt is the
                // baseline the palette was drawn at.
                let sizes = [8.0, 9.0, 10.0, 11.0, 12.0, 14.0, 16.0];
                let mut picked = None;
                egui::ComboBox::from_id_salt("pinsight-font-size")
                    .selected_text(format!("{} pt", self.config.font_size_pt))
                    .width(110.0)
                    .show_ui(ui, |ui| {
                        for size in sizes {
                            if ui
                                .selectable_label(
                                    (size - self.config.font_size_pt).abs() < 0.01,
                                    format!("{size} pt"),
                                )
                                .clicked()
                            {
                                picked = Some(size);
                            }
                        }
                    });
                if let Some(size) = picked {
                    self.config.font_size_pt = size;
                    let _ = self.config.save();
                    self.apply_fonts(&ctx);
                }
                if ui::link_button(ui, p, Icon::Reset, t.reset).clicked() {
                    self.config.font_size_pt = 9.0;
                    let _ = self.config.save();
                    self.apply_fonts(&ctx);
                }
            });

            if let Some(name) = &self.font_report.primary {
                ui.add_space(6.0);
                let mut line = format!("{}: {}", t.font_family, name);
                if let Some(fallback) = &self.font_report.fallback {
                    line.push_str(&format!(" + {fallback}"));
                }
                ui.label(
                    egui::RichText::new(line)
                        .size(ui::scaled(ui, 11.0))
                        .color(p.text_weak),
                );
            }
        });
    }

    /// Custom wallpaper: pick a file, then tune blur, dimming and framing.
    fn background_tab(&mut self, ui: &mut egui::Ui, p: &Palette) {
        let t = self.tr.tr;
        let ctx = ui.ctx().clone();
        ui::card(ui, p, |ui| {
            ui::section_header(ui, p, Icon::Image, t.sec_background);
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(match &self.config.bg_image {
                    Some(path) => path.display().to_string(),
                    None => t.bg_none.to_string(),
                })
                .size(ui::scaled(ui, 11.0))
                .color(p.text_weak),
            );
            ui.add_space(8.0);

            ui.horizontal(|ui| {
                if ui::link_button(ui, p, Icon::Folder, t.bg_choose).clicked() {
                    // Blocking on purpose: it is a modal dialog and the window
                    // has nothing worth painting meanwhile.
                    if let Some(path) = background::pick_image() {
                        self.config.bg_image = Some(path);
                        self.config.bg_blur = self.config.bg_blur.clamp(0.0, 40.0);
                        let _ = self.config.save();
                        self.sync_background(&ctx);
                    }
                }
                if self.config.bg_image.is_some()
                    && ui::link_button(ui, p, Icon::Close, t.bg_clear).clicked()
                {
                    self.config.bg_image = None;
                    let _ = self.config.save();
                    self.sync_background(&ctx);
                }
            });

            if self.config.bg_image.is_some() {
                ui.add_space(10.0);

                ui::field_row(ui, p, t.bg_blur, |ui| {
                    let mut blur = self.config.bg_blur;
                    let response = ui::slider(ui, p, &mut blur, 0.0..=40.0, 0, " px");
                    if response.changed() {
                        self.config.bg_blur = blur;
                        let _ = self.config.save();
                        self.sync_background(&ctx);
                    }
                });

                ui::field_row(ui, p, t.bg_dim, |ui| {
                    let mut dim = self.config.bg_dim;
                    let response = ui::slider(ui, p, &mut dim, 0.0..=0.85, 2, "");
                    if response.changed() {
                        self.config.bg_dim = dim;
                        let _ = self.config.save();
                    }
                });

                ui::field_row(ui, p, t.bg_fit, |ui| {
                    let options = [
                        (BgFit::Cover, t.bg_cover),
                        (BgFit::Contain, t.bg_contain),
                        (BgFit::Stretch, t.bg_stretch),
                    ];
                    if let Some(fit) = ui::segmented(ui, p, self.config.bg_fit, &options) {
                        self.config.bg_fit = fit;
                        let _ = self.config.save();
                    }
                });
            }
        });
    }

    /// Where captures land and where the config lives.
    fn output_tab(&mut self, ui: &mut egui::Ui, p: &Palette) {
        let t = self.tr.tr;
        ui::card(ui, p, |ui| {
            ui::section_header(ui, p, Icon::Folder, t.sec_output);
            ui.add_space(8.0);
            ui::field_row(ui, p, t.output_dir, |ui| {
                // Measure before adding anything: this row lays out
                // right-to-left, so by the time the buttons are in the
                // available width is the leftover, not the row width.
                let width = (ui.available_width() - 210.0).clamp(150.0, 420.0);
                // Right-to-left row: the first widget added sits rightmost.
                if ui::link_button(ui, p, Icon::Folder, t.open_folder).clicked() {
                    util::open_path(&self.config.save_dir);
                }
                if ui::link_button(ui, p, Icon::Check, t.apply).clicked() {
                    let path = PathBuf::from(self.save_dir_draft.trim());
                    if !path.as_os_str().is_empty() {
                        self.config.save_dir = path;
                        let _ = self.config.ensure_save_dir();
                        let _ = self.config.save();
                    }
                }
                ui.add(
                    egui::TextEdit::singleline(&mut self.save_dir_draft)
                        .desired_width(width)
                        .font(egui::TextStyle::Monospace),
                );
            });
            ui.add_space(6.0);
            ui::field_row(ui, p, t.config_file, |ui| {
                ui.label(
                    egui::RichText::new(Config::path().display().to_string())
                        .monospace()
                        .size(ui::scaled(ui, 11.0))
                        .color(p.text_weak),
                );
                if ui::link_button(ui, p, Icon::Folder, t.open_config).clicked() {
                    if let Some(parent) = Config::path().parent() {
                        util::open_path(parent);
                    }
                }
            });
            if !config::is_portable() {
                ui.label(
                    egui::RichText::new(t.config_installed_hint)
                        .size(ui::scaled(ui, 11.0))
                        .color(p.text_weak),
                );
            }
        });

        // ---- naming rule --------------------------------------------------
        ui::card(ui, p, |ui| {
            ui::section_header(ui, p, Icon::Type, t.out_naming);
            ui.add_space(4.0);
            ui.add(
                egui::Label::new(
                    egui::RichText::new(t.out_naming_hint)
                        .size(ui::scaled(ui, 11.0))
                        .color(p.text_weak),
                )
                .wrap(),
            );
            ui.add_space(6.0);
            ui::field_row(ui, p, t.out_naming, |ui| {
                let width = (ui.available_width() - 110.0).clamp(150.0, 420.0);
                if ui::link_button(ui, p, Icon::Reset, t.out_reset_name).clicked() {
                    self.name_template_draft = crate::naming::DEFAULT_TEMPLATE.to_string();
                    self.config.name_template = self.name_template_draft.clone();
                    let _ = self.config.save();
                }
                let response = ui.add(
                    egui::TextEdit::singleline(&mut self.name_template_draft)
                        .desired_width(width)
                        .font(egui::TextStyle::Monospace),
                );
                if response.changed() {
                    self.config.name_template = self.name_template_draft.trim().to_string();
                    let _ = self.config.save();
                }
            });
            ui.add_space(6.0);
            ui::field_row(ui, p, t.out_preview, |ui| {
                let preview = crate::naming::sanitize(&crate::naming::expand(
                    &self.name_template_draft,
                    "Example — 示例窗口",
                ));
                ui.label(
                    egui::RichText::new(format!(
                        "{preview}.{}",
                        self.config.image_format.extension()
                    ))
                    .monospace()
                    .size(ui::scaled(ui, 12.0))
                    .color(p.accent),
                );
            });
            ui.add_space(6.0);
            ui.collapsing(t.out_format_codes, |ui| {
                // Three groups, mirroring the Snipaste naming dialog: date
                // codes, special variables and plain environment variables.
                // Every description comes from the translation table, so the
                // panel is never half English.
                ui.label(
                    egui::RichText::new(t.nm_date_codes)
                        .size(ui::scaled(ui, 11.0))
                        .color(p.text_weak),
                );
                for code in crate::naming::DATE_CODES {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(format!("${code}$"))
                                .monospace()
                                .size(ui::scaled(ui, 11.5))
                                .color(p.accent),
                        );
                        ui.label(
                            egui::RichText::new(naming_code_desc(code, t))
                                .size(ui::scaled(ui, 11.0))
                                .color(p.text_weak),
                        );
                    });
                }

                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new(t.nm_vars)
                        .size(ui::scaled(ui, 11.0))
                        .color(p.text_weak),
                );
                for name in crate::naming::VAR_NAMES {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(format!("%{name}%"))
                                .monospace()
                                .size(ui::scaled(ui, 11.5))
                                .color(p.accent),
                        );
                        ui.label(
                            egui::RichText::new(naming_var_desc(name, t))
                                .size(ui::scaled(ui, 11.0))
                                .color(p.text_weak),
                        );
                    });
                }
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new(t.nm_env_hint)
                        .monospace()
                        .size(ui::scaled(ui, 11.0))
                        .color(p.text_weak),
                );
            });
        });

        // ---- image format + quality --------------------------------------
        ui::card(ui, p, |ui| {
            ui::section_header(ui, p, Icon::Image, t.out_img_format);
            ui::field_row(ui, p, t.out_img_format, |ui| {
                let all = [
                    util::ImageFormat::Png,
                    util::ImageFormat::Jpeg,
                    util::ImageFormat::Webp,
                    util::ImageFormat::Bmp,
                    util::ImageFormat::Tiff,
                    util::ImageFormat::Gif,
                ];
                let label = |f: util::ImageFormat| -> &'static str {
                    match f {
                        util::ImageFormat::Png => "PNG",
                        util::ImageFormat::Jpeg => "JPEG",
                        util::ImageFormat::Webp => "WebP",
                        util::ImageFormat::Bmp => "BMP",
                        util::ImageFormat::Tiff => "TIFF",
                        util::ImageFormat::Gif => "GIF",
                    }
                };
                let mut picked = None;
                egui::ComboBox::from_id_salt("pinsight-image-format")
                    .selected_text(label(self.config.image_format))
                    .width(140.0)
                    .show_ui(ui, |ui| {
                        for format in all {
                            if ui
                                .selectable_label(format == self.config.image_format, label(format))
                                .clicked()
                            {
                                picked = Some(format);
                            }
                        }
                    });
                if let Some(format) = picked {
                    self.config.image_format = format;
                    let _ = self.config.save();
                }
            });
            if self.config.image_format != util::ImageFormat::Png {
                ui::field_row(ui, p, t.out_img_quality, |ui| {
                    let mut value = self.config.image_quality as f32;
                    if ui::slider(ui, p, &mut value, 10.0..=100.0, 0, " %").changed() {
                        self.config.image_quality = value.round() as u8;
                        let _ = self.config.save();
                    }
                });
                ui::field_row(ui, p, t.out_max_kb, |ui| {
                    let mut value = self.config.save_max_kb as f32;
                    if ui::slider(ui, p, &mut value, 0.0..=20480.0, 0, " KB").changed() {
                        self.config.save_max_kb = value.round() as u32;
                        let _ = self.config.save();
                    }
                });
            }
        });

        // ---- save decorations: border / shadow / watermark ----------------
        ui::card(ui, p, |ui| {
            ui::section_header(ui, p, Icon::Layers, t.out_decorations);
            ui.add_space(4.0);
            ui.add(
                egui::Label::new(
                    egui::RichText::new(t.out_decorations_hint)
                        .size(ui::scaled(ui, 11.0))
                        .color(p.text_weak),
                )
                .wrap(),
            );

            // Border frame.
            let mut border_on = self.config.decorations.border.is_some();
            ui::field_row(ui, p, t.deco_border, |ui| {
                if ui::toggle(ui, p, &mut border_on).changed() {
                    self.config.decorations.border = if border_on {
                        Some(crate::decorate::BorderDeco {
                            width: 6,
                            color: [255, 255, 255, 255],
                        })
                    } else {
                        None
                    };
                    let _ = self.config.save();
                }
            });
            if let Some(border) = self.config.decorations.border.clone() {
                ui::field_row(ui, p, t.deco_border_width, |ui| {
                    let mut value = border.width as f32;
                    if ui::slider(ui, p, &mut value, 1.0..=40.0, 0, " px").changed() {
                        if let Some(b) = &mut self.config.decorations.border {
                            b.width = value.round() as u32;
                        }
                        let _ = self.config.save();
                    }
                });
                ui::field_row(ui, p, t.deco_border_color, |ui| {
                    let rgb = [border.color[0], border.color[1], border.color[2]];
                    if ui::color_field(ui, p, rgb).clicked() {
                        self.open_color_picker(crate::picker::ColorTarget::DecoBorder);
                    }
                });
            }

            // Drop shadow.
            let mut shadow_on = self.config.decorations.shadow.is_some();
            ui::field_row(ui, p, t.deco_shadow, |ui| {
                if ui::toggle(ui, p, &mut shadow_on).changed() {
                    self.config.decorations.shadow = if shadow_on {
                        Some(crate::decorate::ShadowDeco {
                            blur: 12,
                            offset_x: 0,
                            offset_y: 6,
                            color: [0, 0, 0],
                            opacity: 120,
                        })
                    } else {
                        None
                    };
                    let _ = self.config.save();
                }
            });
            if let Some(shadow) = self.config.decorations.shadow.clone() {
                ui::field_row(ui, p, t.deco_shadow_blur, |ui| {
                    let mut value = shadow.blur as f32;
                    if ui::slider(ui, p, &mut value, 2.0..=48.0, 0, " px").changed() {
                        if let Some(s) = &mut self.config.decorations.shadow {
                            s.blur = value.round() as u32;
                        }
                        let _ = self.config.save();
                    }
                });
                ui::field_row(ui, p, t.deco_shadow_offset, |ui| {
                    let mut value = shadow.offset_y as f32;
                    if ui::slider(ui, p, &mut value, -24.0..=24.0, 0, " px").changed() {
                        if let Some(s) = &mut self.config.decorations.shadow {
                            s.offset_y = value.round() as i32;
                        }
                        let _ = self.config.save();
                    }
                });
                ui::field_row(ui, p, t.deco_shadow_opacity, |ui| {
                    let mut value = shadow.opacity as f32 / 2.55;
                    if ui::slider(ui, p, &mut value, 0.0..=100.0, 0, " %").changed() {
                        if let Some(s) = &mut self.config.decorations.shadow {
                            s.opacity = (value * 2.55).round() as u8;
                        }
                        let _ = self.config.save();
                    }
                });
                ui::field_row(ui, p, t.deco_shadow_color, |ui| {
                    if ui::color_field(ui, p, shadow.color).clicked() {
                        self.open_color_picker(crate::picker::ColorTarget::DecoShadow);
                    }
                });
            }

            // Watermark.
            let mut wm_on = self.config.decorations.watermark.is_some();
            ui::field_row(ui, p, t.deco_watermark, |ui| {
                if ui::toggle(ui, p, &mut wm_on).changed() {
                    self.config.decorations.watermark = if wm_on {
                        Some(crate::decorate::WatermarkDeco {
                            text: "PinSight".into(),
                            image_path: None,
                            position: crate::decorate::WatermarkPos::BottomRight,
                            opacity: 140,
                            text_scale: 0.08,
                            image_scale: 0.2,
                            margin: 12,
                        })
                    } else {
                        None
                    };
                    let _ = self.config.save();
                }
            });
            if let Some(wm) = self.config.decorations.watermark.clone() {
                ui::field_row(ui, p, t.deco_wm_text, |ui| {
                    let width = (ui.available_width() - 20.0).clamp(120.0, 360.0);
                    let mut text = wm.text.clone();
                    if ui
                        .add(
                            egui::TextEdit::singleline(&mut text)
                                .desired_width(width)
                                .hint_text("PinSight"),
                        )
                        .changed()
                    {
                        if let Some(w) = &mut self.config.decorations.watermark {
                            w.text = text;
                        }
                        let _ = self.config.save();
                    }
                });
                ui::field_row(ui, p, t.deco_wm_position, |ui| {
                    let label = |pos: crate::decorate::WatermarkPos| -> &'static str {
                        match pos {
                            crate::decorate::WatermarkPos::Tile => t.deco_wm_tile,
                            crate::decorate::WatermarkPos::Center => t.deco_wm_center,
                            crate::decorate::WatermarkPos::TopLeft => t.deco_wm_tl,
                            crate::decorate::WatermarkPos::TopRight => t.deco_wm_tr,
                            crate::decorate::WatermarkPos::BottomLeft => t.deco_wm_bl,
                            crate::decorate::WatermarkPos::BottomRight => t.deco_wm_br,
                        }
                    };
                    egui::ComboBox::from_id_salt("pinsight-wm-pos")
                        .selected_text(label(wm.position))
                        .width(150.0)
                        .show_ui(ui, |ui| {
                            let mut picked = None;
                            for pos in crate::decorate::WatermarkPos::ALL {
                                if ui
                                    .selectable_label(pos == wm.position, label(pos))
                                    .clicked()
                                {
                                    picked = Some(pos);
                                }
                            }
                            if let Some(pos) = picked {
                                if let Some(w) = &mut self.config.decorations.watermark {
                                    w.position = pos;
                                }
                                let _ = self.config.save();
                            }
                        });
                });
                ui::field_row(ui, p, t.deco_wm_opacity, |ui| {
                    let mut value = wm.opacity as f32 / 2.55;
                    if ui::slider(ui, p, &mut value, 0.0..=100.0, 0, " %").changed() {
                        if let Some(w) = &mut self.config.decorations.watermark {
                            w.opacity = (value * 2.55).round() as u8;
                        }
                        let _ = self.config.save();
                    }
                });
                ui::field_row(ui, p, t.deco_wm_size, |ui| {
                    let mut value = wm.text_scale * 100.0;
                    if ui::slider(ui, p, &mut value, 2.0..=30.0, 0, " %").changed() {
                        if let Some(w) = &mut self.config.decorations.watermark {
                            w.text_scale = value / 100.0;
                        }
                        let _ = self.config.save();
                    }
                });
                ui::field_row(ui, p, t.deco_wm_margin, |ui| {
                    let mut value = wm.margin as f32;
                    if ui::slider(ui, p, &mut value, 0.0..=96.0, 0, " px").changed() {
                        if let Some(w) = &mut self.config.decorations.watermark {
                            w.margin = value.round() as u32;
                        }
                        let _ = self.config.save();
                    }
                });
                ui::field_row(ui, p, t.deco_wm_image, |ui| {
                    let width = (ui.available_width() - 90.0).clamp(120.0, 300.0);
                    let mut path = wm
                        .image_path
                        .as_ref()
                        .map(|p| p.display().to_string())
                        .unwrap_or_default();
                    if ui
                        .add(
                            egui::TextEdit::singleline(&mut path)
                                .desired_width(width)
                                .hint_text(t.deco_wm_image_hint),
                        )
                        .changed()
                    {
                        if let Some(w) = &mut self.config.decorations.watermark {
                            w.image_path = if path.trim().is_empty() {
                                None
                            } else {
                                Some(PathBuf::from(path.trim()))
                            };
                        }
                        let _ = self.config.save();
                    }
                    if ui::link_button(ui, p, Icon::Folder, t.deco_wm_browse).clicked() {
                        if let Some(picked) = rfd::FileDialog::new()
                            .add_filter("Image", &["png", "jpg", "jpeg", "webp", "bmp", "gif"])
                            .pick_file()
                        {
                            if let Some(w) = &mut self.config.decorations.watermark {
                                w.image_path = Some(picked);
                            }
                            let _ = self.config.save();
                        }
                    }
                });
            }

            // Rounded corners (applied last so the border + shadow are also
            // rounded, matching the PixPin-style look).
            let mut rounded_on = self.config.decorations.rounded.is_some();
            ui::field_row(ui, p, t.deco_rounded, |ui| {
                if ui::toggle(ui, p, &mut rounded_on).changed() {
                    self.config.decorations.rounded = if rounded_on { Some(16) } else { None };
                    let _ = self.config.save();
                }
            });
            if let Some(radius) = self.config.decorations.rounded {
                ui::field_row(ui, p, t.deco_rounded_radius, |ui| {
                    let mut value = radius as f32;
                    if ui::slider(ui, p, &mut value, 0.0..=100.0, 0, " px").changed() {
                        self.config.decorations.rounded = Some(value.round() as u32);
                        let _ = self.config.save();
                    }
                });
            }
        });

        // ---- window shadow (whole-window captures) -------------------------
        ui::card(ui, p, |ui| {
            ui::section_header(ui, p, Icon::Layers, t.ws_section);
            ui::field_row(ui, p, t.ws_mode, |ui| {
                let label = |m: crate::window_shadow::Mode| match m {
                    crate::window_shadow::Mode::Off => t.ws_off,
                    crate::window_shadow::Mode::System => t.ws_system,
                    crate::window_shadow::Mode::Synthetic => t.ws_synthetic,
                };
                let options = crate::window_shadow::Mode::ALL.map(|m| (m, label(m)));
                if let Some(m) = ui::segmented(ui, p, self.config.window_shadow, &options) {
                    self.config.window_shadow = m;
                    let _ = self.config.save();
                }
            });
            if self.config.window_shadow != crate::window_shadow::Mode::Off {
                ui::field_row(ui, p, t.ws_padding, |ui| {
                    let mut value = self.config.window_shadow_padding as f32;
                    if ui::slider(ui, p, &mut value, 0.0..=64.0, 0, " px").changed() {
                        self.config.window_shadow_padding = value.round() as u32;
                        let _ = self.config.save();
                    }
                });
            }
            ui.add(
                egui::Label::new(
                    egui::RichText::new(t.ws_hint)
                        .size(ui::scaled(ui, 11.0))
                        .color(p.text_weak),
                )
                .wrap(),
            );
        });

        // ---- recording ----------------------------------------------------
        ui::card(ui, p, |ui| {
            ui::section_header(ui, p, Icon::Record, t.rec_settings);

            // What the recorder captures: a drawn region, the whole screen,
            // or the foreground window.
            ui::field_row(ui, p, t.rec_mode, |ui| {
                let options = [
                    (config::RecordMode::Region, t.rec_mode_region),
                    (config::RecordMode::Screen, t.rec_mode_screen),
                    (config::RecordMode::Window, t.rec_mode_window),
                ];
                if let Some(mode) = ui::segmented(ui, p, self.config.record_mode, &options) {
                    self.config.record_mode = mode;
                    let _ = self.config.save();
                }
            });

            // Frame rate, 4–60 fps.
            ui::field_row(ui, p, t.rec_fps, |ui| {
                let mut value = self.config.record_fps as f32;
                if ui::slider(ui, p, &mut value, 4.0..=60.0, 0, " fps").changed() {
                    self.config.record_fps = value.round().clamp(4.0, 60.0) as u32;
                    let _ = self.config.save();
                }
            });

            ui::field_row(ui, p, t.rec_max_seconds, |ui| {
                let mut value = self.config.record_max_seconds as f32;
                // 0 renders as "unlimited"; the slider goes to 600 s in 5 s
                // steps, which covers every sane use.
                if ui::slider(ui, p, &mut value, 0.0..=600.0, 0, " s").changed() {
                    self.config.record_max_seconds = value.round() as u32;
                    let _ = self.config.save();
                }
                let text = if self.config.record_max_seconds == 0 {
                    t.rec_unlimited.to_string()
                } else {
                    util::fmt_seconds(self.config.record_max_seconds)
                };
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new(text)
                        .monospace()
                        .size(ui::scaled(ui, 11.0))
                        .color(p.text_weak),
                );
            });
            ui::field_row(ui, p, t.rec_countdown_label, |ui| {
                let mut value = self.config.record_countdown as f32;
                // 0 = off; 3 and 5 are the values every other recorder offers.
                if ui::slider(ui, p, &mut value, 0.0..=10.0, 0, " s").changed() {
                    self.config.record_countdown = value.round() as u32;
                    let _ = self.config.save();
                }
                let text = if self.config.record_countdown == 0 {
                    t.rec_countdown_off.to_string()
                } else {
                    format!("{} s", self.config.record_countdown)
                };
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new(text)
                        .monospace()
                        .size(ui::scaled(ui, 11.0))
                        .color(p.text_weak),
                );
            });

            // Output resolution preset (Source keeps the captured size).
            ui::field_row(ui, p, t.rec_resolution, |ui| {
                let options = [
                    (config::RecordResolution::Source, t.rec_res_source),
                    (config::RecordResolution::R1080, t.rec_res_1080),
                    (config::RecordResolution::R720, t.rec_res_720),
                ];
                if let Some(res) = ui::segmented(ui, p, self.config.record_resolution, &options) {
                    self.config.record_resolution = res;
                    let _ = self.config.save();
                }
            });

            // Webcam picture-in-picture (MP4 path only).
            ui::field_row(ui, p, t.rec_webcam, |ui| {
                if ui::toggle(ui, p, &mut self.config.record_webcam).changed() {
                    let _ = self.config.save();
                }
            });
            if self.config.record_webcam {
                ui::field_row(ui, p, t.rec_webcam_device, |ui| {
                    if ui
                        .text_edit_singleline(&mut self.config.webcam_device)
                        .changed()
                    {
                        self.config.webcam_device = self.config.webcam_device.trim().to_string();
                        let _ = self.config.save();
                    }
                });
            }

            // System / desktop audio (WASAPI loopback on Windows, a monitor
            // device the user has set up on macOS / Linux).
            ui::field_row(ui, p, t.rec_system_audio, |ui| {
                if ui::toggle(ui, p, &mut self.config.record_system_audio).changed() {
                    let _ = self.config.save();
                }
            });
            if self.config.record_system_audio {
                ui::field_row(ui, p, t.rec_system_audio_device, |ui| {
                    if ui
                        .text_edit_singleline(&mut self.config.system_audio_device)
                        .changed()
                    {
                        self.config.system_audio_device =
                            self.config.system_audio_device.trim().to_string();
                        let _ = self.config.save();
                    }
                });
            }

            // Microphone.
            ui::field_row(ui, p, t.rec_mic, |ui| {
                if ui::toggle(ui, p, &mut self.config.record_mic).changed() {
                    let _ = self.config.save();
                }
            });
            if self.config.record_mic {
                ui::field_row(ui, p, t.rec_mic_device, |ui| {
                    if ui
                        .text_edit_singleline(&mut self.config.mic_device)
                        .changed()
                    {
                        self.config.mic_device = self.config.mic_device.trim().to_string();
                        let _ = self.config.save();
                    }
                });
            }

            ui.add_space(2.0);
            ui.label(
                egui::RichText::new(t.rec_device_hint)
                    .size(ui::scaled(ui, 11.0))
                    .color(p.text_weak),
            );
        });

        // ---- clipboard ----------------------------------------------------
        ui::card(ui, p, |ui| {
            ui::section_header(ui, p, Icon::Copy, t.out_clipboard);
            ui::field_row(ui, p, t.out_clipboard, |ui| {
                let options = [
                    (config::ClipboardMode::Image, t.out_clip_image),
                    (config::ClipboardMode::File, t.out_clip_file),
                    (config::ClipboardMode::Disabled, t.out_clip_disabled),
                ];
                if let Some(mode) = ui::segmented(ui, p, self.config.clipboard_mode, &options) {
                    self.config.clipboard_mode = mode;
                    let _ = self.config.save();
                }
            });
            if self.config.clipboard_mode == config::ClipboardMode::Image {
                ui.add_space(4.0);
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(t.out_clip_image_hint)
                            .size(ui::scaled(ui, 11.0))
                            .color(p.text_weak),
                    )
                    .wrap(),
                );
            }
        });

        // ---- upload -------------------------------------------------------
        ui::card(ui, p, |ui| {
            ui::section_header(ui, p, Icon::Globe, t.up_section);
            ui::field_row(ui, p, t.up_enabled, |ui| {
                if ui::toggle(ui, p, &mut self.config.upload.enabled).changed() {
                    let _ = self.config.save();
                }
            });
            ui.add_space(4.0);
            ui::field_row(ui, p, t.up_backend, |ui| {
                let options = [
                    (config::UploadBackend::Http, t.up_http),
                    (config::UploadBackend::Local, t.up_local),
                ];
                if let Some(b) = ui::segmented(ui, p, self.config.upload.backend, &options) {
                    self.config.upload.backend = b;
                    let _ = self.config.save();
                }
            });
            match self.config.upload.backend {
                config::UploadBackend::Http => {
                    // A host preset derives the HTTP knobs; the free-form
                    // fields below are only editable on `Custom`.
                    let preset_label = |v: config::UploadPreset| match v {
                        config::UploadPreset::Custom => t.up_preset_custom,
                        config::UploadPreset::Imgur => "Imgur",
                        config::UploadPreset::SmMs => "SM.MS",
                        config::UploadPreset::Chevereto => "Chevereto",
                        config::UploadPreset::S3Put => "S3 / R2 (presigned PUT)",
                        config::UploadPreset::WebDavPut => "WebDAV (PUT)",
                        config::UploadPreset::Webhook => "Webhook",
                    };
                    ui::field_row(ui, p, t.up_preset, |ui| {
                        egui::ComboBox::from_id_salt("pinsight-upload-preset")
                            .selected_text(preset_label(self.config.upload.preset))
                            .width(240.0)
                            .show_ui(ui, |ui| {
                                for v in config::UploadPreset::ALL {
                                    if ui
                                        .selectable_label(
                                            self.config.upload.preset == v,
                                            preset_label(v),
                                        )
                                        .clicked()
                                    {
                                        self.config.upload.preset = v;
                                        let _ = self.config.save();
                                    }
                                }
                            });
                    });
                    if self.config.upload.preset != config::UploadPreset::Custom {
                        let need = crate::upload_presets::requirements(self.config.upload.preset);
                        let mut required: Vec<&str> = Vec::new();
                        if need.token {
                            required.push(t.up_preset_token);
                        }
                        if need.endpoint {
                            required.push(t.up_preset_endpoint);
                        }
                        if !required.is_empty() {
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(format!(
                                        "{}: {}",
                                        t.up_preset_required,
                                        required.join(" / ")
                                    ))
                                    .size(ui::scaled(ui, 11.0))
                                    .color(p.text_weak),
                                )
                                .wrap(),
                            );
                        }
                        ui::field_row(ui, p, t.up_preset_token, |ui| {
                            if ui
                                .add(
                                    egui::TextEdit::singleline(
                                        &mut self.config.upload.preset_token,
                                    )
                                    .password(true)
                                    .desired_width(240.0),
                                )
                                .changed()
                            {
                                let _ = self.config.save();
                            }
                        });
                        ui::field_row(ui, p, t.up_preset_endpoint, |ui| {
                            if ui
                                .add(
                                    egui::TextEdit::singleline(
                                        &mut self.config.upload.preset_endpoint,
                                    )
                                    .desired_width(240.0),
                                )
                                .changed()
                            {
                                let _ = self.config.save();
                            }
                        });
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(t.up_preset_hint)
                                    .size(ui::scaled(ui, 11.0))
                                    .color(p.text_weak),
                            )
                            .wrap(),
                        );
                        // Presets own these fields; don't show the raw editors
                        // that would immediately be overridden on upload.
                    } else {
                        ui::field_row(ui, p, t.up_url, |ui| {
                            if ui
                                .add(
                                    egui::TextEdit::singleline(&mut self.config.upload.http.url)
                                        .desired_width(280.0),
                                )
                                .changed()
                            {
                                let _ = self.config.save();
                            }
                        });
                        ui::field_row(ui, p, t.up_method, |ui| {
                            let options = [
                                (config::HttpMethod::Post, "POST"),
                                (config::HttpMethod::Put, "PUT"),
                            ];
                            if let Some(m) =
                                ui::segmented(ui, p, self.config.upload.http.method, &options)
                            {
                                self.config.upload.http.method = m;
                                let _ = self.config.save();
                            }
                        });
                        ui::field_row(ui, p, t.up_field, |ui| {
                            if ui
                                .add(
                                    egui::TextEdit::singleline(&mut self.config.upload.http.field)
                                        .desired_width(160.0),
                                )
                                .changed()
                            {
                                let _ = self.config.save();
                            }
                        });
                        ui::field_row(ui, p, t.up_response, |ui| {
                            let options = [
                                (config::UploadResponse::Raw, t.up_resp_raw),
                                (config::UploadResponse::Json, t.up_resp_json),
                            ];
                            if let Some(r) =
                                ui::segmented(ui, p, self.config.upload.http.response, &options)
                            {
                                self.config.upload.http.response = r;
                                let _ = self.config.save();
                            }
                        });
                        if self.config.upload.http.response == config::UploadResponse::Json {
                            ui::field_row(ui, p, t.up_json_field, |ui| {
                                if ui
                                    .add(
                                        egui::TextEdit::singleline(
                                            &mut self.config.upload.http.json_field,
                                        )
                                        .desired_width(160.0),
                                    )
                                    .changed()
                                {
                                    let _ = self.config.save();
                                }
                            });
                        }
                    }
                }
                config::UploadBackend::Local => {
                    ui::field_row(ui, p, t.up_folder, |ui| {
                        if ui::link_button(ui, p, Icon::Folder, t.gif_choose).clicked() {
                            if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                                self.config.upload.local.folder = dir;
                                let _ = self.config.save();
                            }
                        }
                        ui.label(
                            egui::RichText::new(
                                self.config.upload.local.folder.display().to_string(),
                            )
                            .monospace()
                            .size(ui::scaled(ui, 11.0))
                            .color(p.text_weak),
                        );
                    });
                }
            }
            ui.add_space(4.0);
            ui.add(
                egui::Label::new(
                    egui::RichText::new(t.up_hint)
                        .size(ui::scaled(ui, 11.0))
                        .color(p.text_weak),
                )
                .wrap(),
            );
        });
    }

    /// Language, startup behaviour and where the config lives.
    fn general_tab(&mut self, ui: &mut egui::Ui, p: &Palette) {
        let t = self.tr.tr;
        let ctx = ui.ctx().clone();
        ui::card(ui, p, |ui| {
            ui::section_header(ui, p, Icon::Settings, t.tab_general);
            ui.add_space(8.0);

            ui::field_row(ui, p, t.language, |ui| {
                let mut picked = None;
                egui::ComboBox::from_id_salt("pinsight-lang")
                    .selected_text(self.config.lang.display_name(self.config.lang))
                    .width(168.0)
                    .show_ui(ui, |ui| {
                        for lang in Lang::ALL {
                            if ui
                                .selectable_label(
                                    self.config.lang == lang,
                                    lang.display_name(self.config.lang),
                                )
                                .clicked()
                            {
                                picked = Some(lang);
                            }
                        }
                    });
                if let Some(lang) = picked {
                    self.set_language(lang, &ctx);
                }
            });

            ui::field_row(ui, p, t.run_at_startup, |ui| {
                let mut on = self.config.run_at_startup;
                if ui::toggle(ui, p, &mut on).changed() {
                    self.config.run_at_startup = on;
                    if startup::set_enabled(on) {
                        let _ = self.config.save();
                        self.toast(t.gen_autostart_saved, false);
                    } else {
                        self.config.run_at_startup = !on;
                        self.toast(t.startup_failed, true);
                    }
                }
            });

            ui::field_row(ui, p, t.close_to_tray, |ui| {
                if ui::toggle(ui, p, &mut self.config.close_to_tray).changed() {
                    let _ = self.config.save();
                }
            });

            ui::field_row(ui, p, t.gen_auto_backup, |ui| {
                if ui::toggle(ui, p, &mut self.config.auto_backup_config).changed() {
                    let _ = self.config.save();
                }
            });

            ui::field_row(ui, p, t.gen_enhanced_tray, |ui| {
                if ui::toggle(ui, p, &mut self.config.enhanced_tray).changed() {
                    let _ = self.config.save();
                }
            });

            ui::field_row(ui, p, t.tray_icon_style, |ui| {
                let options = [
                    (config::TrayIconStyle::Auto, t.tray_icon_auto),
                    (config::TrayIconStyle::White, t.tray_icon_white),
                    (config::TrayIconStyle::Color, t.tray_icon_color),
                    (config::TrayIconStyle::Custom, t.tray_icon_custom),
                ];
                if let Some(style) = ui::segmented(ui, p, self.config.tray_icon_style, &options) {
                    self.config.tray_icon_style = style;
                    let _ = self.config.save();
                    // Rebuild the icon in place: dropping the old tray removes
                    // the shell icon, installing again picks up the new art.
                    self.tray_reset();
                    self.install_tray(&ctx);
                    // Title bar / taskbar follow the same style.
                    self.apply_window_icon(&ctx);
                }
            });

            if self.config.tray_icon_style == config::TrayIconStyle::Custom {
                ui::field_row(ui, p, "", |ui| {
                    if ui::link_button(ui, p, Icon::Image, t.tray_icon_custom).clicked() {
                        if let Some(path) = rfd::FileDialog::new()
                            .add_filter("PNG", &["png", "ico", "jpg", "jpeg"])
                            .pick_file()
                        {
                            self.config.tray_icon_path = Some(path);
                            let _ = self.config.save();
                            self.tray_reset();
                            self.install_tray(&ctx);
                            self.apply_window_icon(&ctx);
                        }
                    }
                });
            }

            ui::field_row(ui, p, t.gen_admin_restart, |ui| {
                if ui::link_button(ui, p, Icon::Settings, t.tray_restart).clicked() {
                    self.restart_elevated(&ctx);
                }
            });

            // The generator is also in the tray menu; a settings entry makes
            // it discoverable without hunting through the tray.
            ui::field_row(ui, p, t.qr_gen_title, |ui| {
                if ui::link_button(ui, p, Icon::Qr, t.qr_gen_launch).clicked() {
                    self.qr_gen_open = true;
                }
            });

            ui::field_row(ui, p, t.gen_log_level, |ui| {
                let label = |l: config::LogLevel| match l {
                    config::LogLevel::Error => t.log_error,
                    config::LogLevel::Warn => t.log_warn,
                    config::LogLevel::Info => t.log_info,
                    config::LogLevel::Debug => t.log_debug,
                    config::LogLevel::Trace => t.log_trace,
                };
                egui::ComboBox::from_id_salt("log-level")
                    .selected_text(label(self.config.log_level))
                    .width(140.0)
                    .show_ui(ui, |ui| {
                        for level in config::LogLevel::ALL {
                            if ui
                                .selectable_label(self.config.log_level == level, label(level))
                                .clicked()
                            {
                                self.config.log_level = level;
                                let _ = self.config.save();
                            }
                        }
                    });
            });

            ui::field_row(ui, p, t.gen_config, |ui| {
                let path = config::paths().config.clone();
                let shown = path
                    .parent()
                    .map(|d| d.display().to_string())
                    .unwrap_or_else(|| path.display().to_string());
                // Right-to-left row: the actions come first so they land on the
                // right, then the path fills the space to their left.
                // Portable mode stores everything next to the exe, so a custom
                // folder would be ignored — don't offer the change there.
                if !config::is_portable()
                    && ui::link_button(ui, p, Icon::Folder, t.cfg_dir_change).clicked()
                {
                    if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                        self.config_move = Some(ConfigMove::Confirm { dir });
                    }
                }
                if ui::link_button(ui, p, Icon::Folder, t.gen_open_folder).clicked() {
                    if let Some(dir) = path.parent() {
                        util::open_path(dir);
                    }
                }
                let mut job = egui::text::LayoutJob::simple(
                    shown,
                    egui::FontId::monospace(11.0),
                    p.text_weak,
                    330.0,
                );
                job.wrap.max_rows = 1;
                job.wrap.overflow_character = Some('…');
                ui.add(egui::Label::new(job).selectable(false));
            });
        });

        // Translation: provider + target language for the OCR panel's button.
        ui::card(ui, p, |ui| {
            ui::section_header(ui, p, Icon::Ocr, t.tr_settings);
            ui.add_space(8.0);
            let current = crate::translate::Provider::parse(&self.config.translate.provider);
            let provider_label = |prov: crate::translate::Provider| match prov {
                crate::translate::Provider::Google => t.tr_google,
                crate::translate::Provider::DeepL => t.tr_deepl,
                crate::translate::Provider::Custom => t.tr_custom,
            };
            ui::field_row(ui, p, t.tr_provider, |ui| {
                egui::ComboBox::from_id_salt("pinsight-tr-provider")
                    .selected_text(provider_label(current))
                    .width(168.0)
                    .show_ui(ui, |ui| {
                        for prov in crate::translate::Provider::ALL {
                            if ui
                                .selectable_label(current == prov, provider_label(prov))
                                .clicked()
                            {
                                self.config.translate.provider = prov.key().to_string();
                                let _ = self.config.save();
                            }
                        }
                    });
            });
            ui::field_row(ui, p, t.tr_target, |ui| {
                egui::ComboBox::from_id_salt("pinsight-tr-target")
                    .selected_text(self.config.translate.target.as_str())
                    .width(168.0)
                    .show_ui(ui, |ui| {
                        for code in ["zh-CN", "zh-TW", "en", "ja", "ko", "fr", "de", "ru", "es"] {
                            if ui
                                .selectable_label(self.config.translate.target == code, code)
                                .clicked()
                            {
                                self.config.translate.target = code.to_string();
                                let _ = self.config.save();
                            }
                        }
                    });
            });
            if current == crate::translate::Provider::Custom {
                ui::field_row(ui, p, t.tr_endpoint, |ui| {
                    if ui
                        .add(
                            egui::TextEdit::singleline(&mut self.config.translate.endpoint)
                                .desired_width(220.0)
                                .hint_text(t.tr_endpoint_hint),
                        )
                        .changed()
                    {
                        let _ = self.config.save();
                    }
                });
            }
            // DeepL requires a key; custom endpoints accept an optional one.
            if current == crate::translate::Provider::DeepL
                || current == crate::translate::Provider::Custom
            {
                ui::field_row(ui, p, t.tr_key, |ui| {
                    // Bind the config field directly: egui keeps the text in
                    // the caller's buffer, so a per-frame clone would discard
                    // every keystroke. Commit on each change like the other
                    // text fields on this page.
                    if ui
                        .add(
                            egui::TextEdit::singleline(&mut self.config.translate.key)
                                .password(true)
                                .desired_width(168.0),
                        )
                        .changed()
                    {
                        let _ = self.config.save();
                    }
                });
            }
            ui.label(egui::RichText::new(t.tr_hint).small().color(p.text_weak));
        });
    }

    /// Selection border, mask and overlay helpers.
    fn capture_tab(&mut self, ui: &mut egui::Ui, p: &Palette) {
        let t = self.tr.tr;
        let click_label = |a: config::ClickAction| match a {
            config::ClickAction::Copy => t.click_copy,
            config::ClickAction::Pin => t.click_pin,
            config::ClickAction::Save => t.click_save,
            config::ClickAction::Nothing => t.click_nothing,
        };

        // ---- display ------------------------------------------------------
        ui::card(ui, p, |ui| {
            ui::section_header(ui, p, Icon::Crop, t.sec_capture);
            ui.add_space(8.0);

            ui::field_row(ui, p, t.cap_border, |ui| {
                let mut width = self.config.capture_border_width;
                if ui::slider(ui, p, &mut width, 1.0..=6.0, 1, " px").changed() {
                    self.config.capture_border_width = width;
                    let _ = self.config.save();
                }
            });

            ui::field_row(ui, p, t.cap_mask, |ui| {
                let mut alpha = self.config.capture_mask_alpha as f32;
                if ui::slider(ui, p, &mut alpha, 0.0..=220.0, 0, "").changed() {
                    self.config.capture_mask_alpha = alpha.round() as u8;
                    let _ = self.config.save();
                }
            });

            ui::field_row(ui, p, t.cap_mask_color, |ui| {
                let rgb = self.config.capture_mask_color;
                if ui::color_field(ui, p, rgb).clicked() {
                    self.open_color_picker(crate::picker::ColorTarget::CaptureMask);
                }
            });

            ui::field_row(ui, p, t.cap_anchors, |ui| {
                if ui::toggle(ui, p, &mut self.config.capture_anchors).changed() {
                    let _ = self.config.save();
                }
            });

            ui::field_row(ui, p, t.cap_anchor_color, |ui| {
                let rgb = self.config.capture_anchor_color;
                if ui::color_field(ui, p, rgb).clicked() {
                    self.open_color_picker(crate::picker::ColorTarget::CaptureAnchor);
                }
            });

            ui::field_row(ui, p, t.cap_crosshair, |ui| {
                if ui::toggle(ui, p, &mut self.config.capture_crosshair).changed() {
                    let _ = self.config.save();
                }
            });

            ui::field_row(ui, p, t.cap_hints, |ui| {
                if ui::toggle(ui, p, &mut self.config.capture_hints).changed() {
                    let _ = self.config.save();
                }
            });

            ui::field_row(ui, p, t.cap_magnifier, |ui| {
                if ui::toggle(ui, p, &mut self.config.capture_magnifier).changed() {
                    let _ = self.config.save();
                }
            });

            if self.config.capture_magnifier {
                ui::field_row(ui, p, t.cap_magnifier_size, |ui| {
                    let mut value = self.config.capture_magnifier_size as f32;
                    if ui::slider(ui, p, &mut value, 5.0..=31.0, 0, " px").changed() {
                        // The overlay renders an odd number of cells so the
                        // cursor always lands on a whole one.
                        self.config.capture_magnifier_size =
                            (value.round() as u32).clamp(5, 31) | 1;
                        let _ = self.config.save();
                    }
                });

                ui::field_row(ui, p, t.cap_color_format, |ui| {
                    let options = [
                        (config::ColorFormat::Hex, t.fmt_hex),
                        (config::ColorFormat::Rgb, t.fmt_rgb),
                        (config::ColorFormat::Hsl, t.fmt_hsl),
                    ];
                    if let Some(fmt) = ui::segmented(ui, p, self.config.color_format, &options) {
                        self.config.color_format = fmt;
                        let _ = self.config.save();
                    }
                });
            }

            ui::field_row(ui, p, t.cap_pointer, |ui| {
                if ui::toggle(ui, p, &mut self.config.capture_pointer).changed() {
                    let _ = self.config.save();
                }
            });

            ui.add_space(8.0);
            ui::field_row(ui, p, t.control_snap_level, |ui| {
                let level_options: [(crate::snap::ControlLevel, &str); 3] = [
                    (crate::snap::ControlLevel::Control, t.control_level_control),
                    (
                        crate::snap::ControlLevel::Container,
                        t.control_level_container,
                    ),
                    (crate::snap::ControlLevel::Window, t.control_level_window),
                ];
                if let Some(level) =
                    ui::segmented(ui, p, self.config.control_snap_level, &level_options)
                {
                    self.config.control_snap_level = level;
                    let _ = self.config.save();
                }
            });
            ui.add(
                egui::Label::new(
                    egui::RichText::new(t.control_snap_hint)
                        .size(ui::scaled(ui, 11.0))
                        .color(p.text_weak),
                )
                .wrap(),
            );

            ui.add_space(8.0);
            ui.label(
                egui::RichText::new(t.cursor_effects)
                    .size(ui::scaled(ui, 13.0))
                    .color(p.text)
                    .strong(),
            );
            ui.add(
                egui::Label::new(
                    egui::RichText::new(t.cursor_effects_hint)
                        .size(ui::scaled(ui, 11.0))
                        .color(p.text_weak),
                )
                .wrap(),
            );
            ui.add_space(4.0);
            ui::field_row(ui, p, t.cursor_effects, |ui| {
                if ui::toggle(ui, p, &mut self.config.show_cursor_effects).changed() {
                    let _ = self.config.save();
                }
            });
            ui::field_row(ui, p, t.cursor_highlight_color, |ui| {
                let rgb = self.config.cursor_highlight_color;
                if ui::color_field(ui, p, rgb).clicked() {
                    self.open_color_picker(crate::picker::ColorTarget::CursorHighlight);
                }
            });
            ui::field_row(ui, p, t.cursor_click_color, |ui| {
                let rgb = self.config.cursor_click_color;
                if ui::color_field(ui, p, rgb).clicked() {
                    self.open_color_picker(crate::picker::ColorTarget::CursorClick);
                }
            });
            ui::field_row(ui, p, t.cursor_ring_radius, |ui| {
                let mut value = self.config.cursor_ring_radius as f32;
                if ui::slider(ui, p, &mut value, 6.0..=48.0, 0, " px").changed() {
                    self.config.cursor_ring_radius = value.round() as u32;
                    let _ = self.config.save();
                }
            });

            ui.add_space(2.0);
            ui::field_row(ui, p, t.hdr_state, |ui| {
                let active = crate::hdr::any_hdr();
                ui.label(
                    egui::RichText::new(if active { t.hdr_detected } else { t.hdr_none })
                        .size(ui::scaled(ui, 12.0))
                        .color(if active { p.warn } else { p.text_weak }),
                );
            });

            ui::field_row(ui, p, t.hdr_fix, |ui| {
                if ui::toggle(ui, p, &mut self.config.hdr_fix).changed() {
                    crate::capture::set_prefer_sdr_on_hdr(self.config.hdr_fix);
                    let _ = self.config.save();
                }
            });
            ui.add_space(2.0);
            ui.add(
                egui::Label::new(
                    egui::RichText::new(t.hdr_fix_hint)
                        .size(ui::scaled(ui, 11.0))
                        .color(p.text_weak),
                )
                .wrap(),
            );
        });

        // ---- behaviour ----------------------------------------------------
        ui::card(ui, p, |ui| {
            ui::section_header(ui, p, Icon::Settings, t.cap_behavior);
            ui::field_row(ui, p, t.cap_history_limit, |ui| {
                let mut value = self.config.capture_history_limit as f32;
                if ui::slider(ui, p, &mut value, 1.0..=200.0, 0, "").changed() {
                    self.config.capture_history_limit = value.round() as u32;
                    let _ = self.config.save();
                }
            });
        });

        // ---- scrolling capture --------------------------------------------
        ui::card(ui, p, |ui| {
            ui::section_header(ui, p, Icon::Crop, t.long_settings);
            ui::field_row(ui, p, t.long_direction, |ui| {
                let options = [(false, t.long_dir_vertical), (true, t.long_dir_horizontal)];
                if let Some(horizontal) =
                    ui::segmented(ui, p, self.config.long_capture_horizontal, &options)
                {
                    self.config.long_capture_horizontal = horizontal;
                    let _ = self.config.save();
                }
            });
            ui::field_row(ui, p, t.long_max_height, |ui| {
                let mut value = self.config.long_capture_max_height as f32;
                if ui::slider(ui, p, &mut value, 2000.0..=60000.0, 0, " px").changed() {
                    self.config.long_capture_max_height = (value.round() as u32).max(2000);
                    let _ = self.config.save();
                }
            });

            ui::field_row(ui, p, t.long_scroll_ticks, |ui| {
                let mut value = self.config.long_scroll_ticks as f32;
                if ui::slider(ui, p, &mut value, 1.0..=24.0, 0, "").changed() {
                    self.config.long_scroll_ticks = value.round() as u32;
                    let _ = self.config.save();
                }
            });

            ui::field_row(ui, p, t.long_scroll_delay, |ui| {
                let mut value = self.config.long_scroll_delay_ms as f32;
                if ui::slider(ui, p, &mut value, 80.0..=2000.0, 0, " ms").changed() {
                    self.config.long_scroll_delay_ms = value.round() as u32;
                    let _ = self.config.save();
                }
            });

            ui::field_row(ui, p, t.long_diff_threshold, |ui| {
                let mut value = self.config.long_diff_threshold;
                if ui::slider(ui, p, &mut value, 0.2..=12.0, 1, "").changed() {
                    self.config.long_diff_threshold = value;
                    let _ = self.config.save();
                }
            });

            ui::field_row(ui, p, t.long_idle_limit, |ui| {
                let mut value = self.config.long_idle_limit as f32;
                if ui::slider(ui, p, &mut value, 1.0..=60.0, 0, "").changed() {
                    self.config.long_idle_limit = value.round() as u32;
                    let _ = self.config.save();
                }
            });

            ui::field_row(ui, p, t.long_manual_idle, |ui| {
                let mut value = self.config.long_manual_idle_limit as f32;
                if ui::slider(ui, p, &mut value, 5.0..=300.0, 0, "").changed() {
                    self.config.long_manual_idle_limit = value.round() as u32;
                    let _ = self.config.save();
                }
            });

            ui::field_row(ui, p, t.long_max_frames, |ui| {
                let mut value = self.config.long_max_frames as f32;
                if ui::slider(ui, p, &mut value, 10.0..=2000.0, 0, "").changed() {
                    self.config.long_max_frames = value.round() as u32;
                    let _ = self.config.save();
                }
            });

            ui.add_space(4.0);
            ui.add(
                egui::Label::new(
                    egui::RichText::new(t.long_settings_hint)
                        .size(ui::scaled(ui, 11.0))
                        .color(p.text_weak),
                )
                .wrap(),
            );
        });

        // ---- keys ---------------------------------------------------------
        ui::card(ui, p, |ui| {
            ui::section_header(ui, p, Icon::Keyboard, t.cap_keys);
            ui::field_row(ui, p, t.cap_delay, |ui| {
                let mut value = self.config.capture_delay_secs as f32;
                if ui::slider(ui, p, &mut value, 0.0..=30.0, 0, "s").changed() {
                    self.config.capture_delay_secs = value.round() as u32;
                    let _ = self.config.save();
                }
            });
            ui::field_row(ui, p, t.cap_esc_confirm, |ui| {
                if ui::toggle(ui, p, &mut self.config.capture_esc_confirm).changed() {
                    let _ = self.config.save();
                }
            });

            ui::field_row(ui, p, t.cap_double_click, |ui| {
                egui::ComboBox::from_id_salt("cap-double")
                    .selected_text(click_label(self.config.capture_double_click))
                    .width(168.0)
                    .show_ui(ui, |ui| {
                        for action in config::ClickAction::ALL {
                            if ui
                                .selectable_label(
                                    self.config.capture_double_click == action,
                                    click_label(action),
                                )
                                .clicked()
                            {
                                self.config.capture_double_click = action;
                                let _ = self.config.save();
                            }
                        }
                    });
            });

            ui::field_row(ui, p, t.cap_middle_click, |ui| {
                egui::ComboBox::from_id_salt("cap-middle")
                    .selected_text(click_label(self.config.capture_middle_click))
                    .width(168.0)
                    .show_ui(ui, |ui| {
                        for action in config::ClickAction::ALL {
                            if ui
                                .selectable_label(
                                    self.config.capture_middle_click == action,
                                    click_label(action),
                                )
                                .clicked()
                            {
                                self.config.capture_middle_click = action;
                                let _ = self.config.save();
                            }
                        }
                    });
            });
        });

        // ---- sound --------------------------------------------------------
        ui::card(ui, p, |ui| {
            ui::section_header(ui, p, Icon::Info, t.cap_sound);
            ui::field_row(ui, p, t.cap_sound_copy, |ui| {
                if ui::toggle(ui, p, &mut self.config.capture_sound_copy).changed() {
                    let _ = self.config.save();
                }
            });
            ui::field_row(ui, p, t.cap_sound_save, |ui| {
                if ui::toggle(ui, p, &mut self.config.capture_sound_save).changed() {
                    let _ = self.config.save();
                }
            });
            ui::field_row(ui, p, t.cap_sound_file, |ui| {
                if let Some(path) = &self.config.sound_file {
                    let name = path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| "file".into());
                    ui.label(name);
                    if ui::link_button(ui, p, Icon::Reset, t.reset).clicked() {
                        self.config.sound_file = None;
                        let _ = self.config.save();
                    }
                }
                if ui::link_button(ui, p, Icon::Folder, t.cap_sound_browse).clicked() {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("Audio", &["wav", "mp3", "ogg", "m4a", "flac"])
                        .pick_file()
                    {
                        self.config.sound_file = Some(path);
                        let _ = self.config.save();
                    }
                }
            });
        });

        // ---- automation ---------------------------------------------------
        ui::card(ui, p, |ui| {
            ui::section_header(ui, p, Icon::Record, t.sec_automation);
            ui.add_space(4.0);
            ui.add(
                egui::Label::new(
                    egui::RichText::new(t.auto_hint)
                        .size(ui::scaled(ui, 11.0))
                        .color(p.text_weak),
                )
                .wrap(),
            );
            ui.add_space(6.0);

            ui::field_row(ui, p, t.auto_enable, |ui| {
                if ui::toggle(ui, p, &mut self.config.automation.enabled).changed() {
                    // Restart the countdowns so enabling after a long idle does
                    // not immediately fire a backlog of interval captures.
                    self.auto_last_fire = Instant::now();
                    self.auto_last_sample = Instant::now();
                    self.auto_count = 0;
                    self.auto_prev_frame = None;
                    let _ = self.config.save();
                }
            });

            // Interval as a numeric field. `field_row` is right-to-left, so a
            // single text edit sits flush right.
            ui::field_row(ui, p, t.auto_interval, |ui| {
                let mut secs = self.config.automation.interval_secs.to_string();
                if ui
                    .add_sized(
                        egui::vec2(90.0, 24.0),
                        egui::TextEdit::singleline(&mut secs),
                    )
                    .changed()
                {
                    self.config.automation.interval_secs =
                        secs.trim().parse::<u64>().unwrap_or(0).min(86_400);
                    let _ = self.config.save();
                }
            });

            ui::field_row(ui, p, t.auto_daily, |ui| {
                if ui
                    .text_edit_singleline(&mut self.auto_daily_draft)
                    .lost_focus()
                {
                    self.config.automation.daily_times = self
                        .auto_daily_draft
                        .split(',')
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .collect();
                    let _ = self.config.save();
                }
            });

            ui::field_row(ui, p, t.auto_monitor, |ui| {
                if ui::toggle(ui, p, &mut self.config.automation.monitor_enabled).changed() {
                    self.auto_prev_frame = None;
                    let _ = self.config.save();
                }
            });

            ui::field_row(ui, p, t.auto_threshold, |ui| {
                let mut v = self.config.automation.monitor_threshold;
                if ui::slider(ui, p, &mut v, 0.0..=64.0, 1, "").changed() {
                    self.config.automation.monitor_threshold = v;
                    let _ = self.config.save();
                }
            });

            ui::field_row(ui, p, t.auto_workflow, |ui| {
                if ui
                    .text_edit_singleline(&mut self.auto_workflow_draft)
                    .lost_focus()
                {
                    self.config.automation.workflow = self
                        .auto_workflow_draft
                        .split(',')
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .collect();
                    let _ = self.config.save();
                }
            });
            ui.add(
                egui::Label::new(
                    egui::RichText::new(t.auto_workflow_hint)
                        .size(ui::scaled(ui, 11.0))
                        .color(p.text_weak),
                )
                .wrap(),
            );

            ui::field_row(ui, p, t.auto_max, |ui| {
                let mut n = self.config.automation.max_captures.to_string();
                if ui
                    .add_sized(egui::vec2(90.0, 24.0), egui::TextEdit::singleline(&mut n))
                    .changed()
                {
                    self.config.automation.max_captures =
                        n.trim().parse::<u32>().unwrap_or(0).min(100_000);
                    let _ = self.config.save();
                }
            });
        });
    }

    /// Pin window defaults.
    fn pins_tab(&mut self, ui: &mut egui::Ui, p: &Palette) {
        let t = self.tr.tr;
        ui::section_header(ui, p, Icon::Pin, t.sec_pins);
        ui.add_space(10.0);
        // Sub-page switch, mirroring Snipaste: display / behavior / convert.
        let subs: [(PinsSub, &str); 3] = [
            (PinsSub::Display, t.pin_sub_display),
            (PinsSub::Behavior, t.pin_sub_behavior),
            (PinsSub::Convert, t.pin_sub_convert),
        ];
        if let Some(sub) = ui::segmented(ui, p, self.pins_sub, &subs) {
            self.pins_sub = sub;
        }
        ui.add_space(12.0);
        match self.pins_sub {
            PinsSub::Display => self.pins_display_tab(ui, p),
            PinsSub::Behavior => self.pins_behavior_tab(ui, p),
            PinsSub::Convert => self.pins_convert_tab(ui, p),
        }
    }

    /// How a pin looks: shadow, opacity, size and thumbnail size.
    fn pins_display_tab(&mut self, ui: &mut egui::Ui, p: &Palette) {
        let t = self.tr.tr;
        ui::card(ui, p, |ui| {
            ui::section_header(ui, p, Icon::Layers, t.pin_sub_display);
            ui.add_space(8.0);

            ui::field_row(ui, p, t.pin_shadow, |ui| {
                if ui::toggle(ui, p, &mut self.config.pin_shadow).changed() {
                    let _ = self.config.save();
                }
            });

            ui::field_row(ui, p, t.pin_shadow_color, |ui| {
                let rgb = self.config.pin_shadow_color;
                if ui::color_field(ui, p, rgb).clicked() {
                    self.open_color_picker(crate::picker::ColorTarget::PinShadow);
                }
            });

            ui::field_row(ui, p, t.pin_opacity, |ui| {
                let mut value = self.config.pin_opacity as f32;
                if ui::slider(ui, p, &mut value, 20.0..=100.0, 0, " %").changed() {
                    self.config.pin_opacity = value.round() as u8;
                    let _ = self.config.save();
                }
            });

            ui::field_row(ui, p, t.pin_max_size, |ui| {
                let mut value = self.config.pin_max_size as f32;
                if ui::slider(ui, p, &mut value, 320.0..=8000.0, 0, " px").changed() {
                    self.config.pin_max_size = value.round() as u32;
                    let _ = self.config.save();
                }
            });

            ui::field_row(ui, p, t.pin_thumb, |ui| {
                let mut value = self.config.pin_thumb as f32;
                if ui::slider(ui, p, &mut value, 40.0..=160.0, 0, " px").changed() {
                    self.config.pin_thumb = value.round() as u32;
                    let _ = self.config.save();
                }
            });

            ui::field_row(ui, p, t.pin_grid_label, |ui| {
                let mut value = self.config.pin_grid as f32;
                if ui::slider(ui, p, &mut value, 1.0..=128.0, 0, " px").changed() {
                    self.config.pin_grid = value.round() as u32;
                    let _ = self.config.save();
                }
            });
            ui.add(
                egui::Label::new(
                    egui::RichText::new(t.pin_grid_hint)
                        .size(ui::scaled(ui, 11.0))
                        .color(p.text_weak),
                )
                .wrap(),
            );
        });
    }

    /// How a pin reacts to the mouse.
    fn pins_behavior_tab(&mut self, ui: &mut egui::Ui, p: &Palette) {
        let t = self.tr.tr;
        ui::card(ui, p, |ui| {
            ui::section_header(ui, p, Icon::Settings, t.pin_sub_behavior);
            ui.add_space(8.0);

            ui::field_row(ui, p, t.pin_wheel_zoom, |ui| {
                if ui::toggle(ui, p, &mut self.config.pin_wheel_zoom).changed() {
                    let _ = self.config.save();
                }
            });

            ui::field_row(ui, p, t.pin_zoom_at_cursor, |ui| {
                if ui::toggle(ui, p, &mut self.config.pin_zoom_at_cursor).changed() {
                    let _ = self.config.save();
                }
            });

            ui::field_row(ui, p, t.pin_smooth_zoom, |ui| {
                if ui::toggle(ui, p, &mut self.config.pin_smooth_zoom).changed() {
                    let _ = self.config.save();
                }
            });

            ui::field_row(ui, p, t.pin_middle_close, |ui| {
                if ui::toggle(ui, p, &mut self.config.pin_middle_close).changed() {
                    let _ = self.config.save();
                }
            });

            ui::field_row(ui, p, t.pin_restore_startup, |ui| {
                if ui::toggle(ui, p, &mut self.config.restore_pins_on_startup).changed() {
                    if !self.config.restore_pins_on_startup {
                        crate::pin_restore::clear(&self.config.save_dir);
                    }
                    let _ = self.config.save();
                }
            });

            ui::field_row(ui, p, t.pin_restore_limit, |ui| {
                let mut value = self.config.pin_restore_limit as f32;
                if ui::slider(ui, p, &mut value, 0.0..=50.0, 0, "").changed() {
                    self.config.pin_restore_limit = value.round() as u32;
                    // Shrinking the ring drops the oldest entries immediately.
                    while self.closed_pins.len() > self.config.pin_restore_limit as usize {
                        self.closed_pins.pop_front();
                    }
                    let _ = self.config.save();
                }
            });

            ui::field_row(ui, p, t.pin_keep_position, |ui| {
                if ui::toggle(ui, p, &mut self.config.pin_keep_position).changed() {
                    let _ = self.config.save();
                }
            });

            ui::field_row(ui, p, t.pin_through, |ui| {
                if ui::toggle(ui, p, &mut self.config.pin_through).changed() {
                    let _ = self.config.save();
                }
            });

            ui.add_space(8.0);
            ui.add(
                egui::Label::new(
                    egui::RichText::new(t.pin_behavior_note)
                        .size(ui::scaled(ui, 11.0))
                        .color(p.text_weak),
                )
                .wrap(),
            );
        });
    }

    /// How text is turned into an image when it is pinned.
    fn pins_convert_tab(&mut self, ui: &mut egui::Ui, p: &Palette) {
        let t = self.tr.tr;
        ui::card(ui, p, |ui| {
            ui::section_header(ui, p, Icon::Type, t.pin_sub_convert);
            ui.add_space(8.0);

            ui::field_row(ui, p, t.pin_text_to_image, |ui| {
                if ui::toggle(ui, p, &mut self.config.pin_text_to_image).changed() {
                    let _ = self.config.save();
                }
            });

            ui::field_row(ui, p, t.pin_text_margin, |ui| {
                let mut value = self.config.pin_text_margin as f32;
                if ui::slider(ui, p, &mut value, 0.0..=64.0, 0, " px").changed() {
                    self.config.pin_text_margin = value.round() as u32;
                    let _ = self.config.save();
                }
            });

            ui::field_row(ui, p, t.pin_text_max_width, |ui| {
                let mut value = self.config.pin_text_max_width as f32;
                if ui::slider(ui, p, &mut value, 240.0..=2000.0, 0, " px").changed() {
                    self.config.pin_text_max_width = value.round() as u32;
                    let _ = self.config.save();
                }
            });

            ui::field_row(ui, p, t.pin_text_font_size, |ui| {
                let mut value = self.config.pin_text_font_size as f32;
                if ui::slider(ui, p, &mut value, 8.0..=96.0, 0, " px").changed() {
                    self.config.pin_text_font_size = value.round() as u32;
                    let _ = self.config.save();
                }
            });

            ui::field_row(ui, p, t.pin_text_bg, |ui| {
                let rgb = self.config.pin_text_bg;
                if ui::color_field(ui, p, rgb).clicked() {
                    self.open_color_picker(crate::picker::ColorTarget::PinTextBg);
                }
            });

            ui::field_row(ui, p, t.pin_text_fg, |ui| {
                let rgb = self.config.pin_text_fg;
                if ui::color_field(ui, p, rgb).clicked() {
                    self.open_color_picker(crate::picker::ColorTarget::PinTextFg);
                }
            });

            ui::field_row(ui, p, t.pin_skip_file_paths, |ui| {
                if ui::toggle(ui, p, &mut self.config.pin_skip_file_paths).changed() {
                    let _ = self.config.save();
                }
            });

            ui.add_space(8.0);
            ui.add(
                egui::Label::new(
                    egui::RichText::new(t.pin_text_to_image_hint)
                        .size(ui::scaled(ui, 11.0))
                        .color(p.text_weak),
                )
                .wrap(),
            );
        });
    }

    /// Global hotkeys plus the in-app (overlay) shortcuts.
    fn controls_tab(&mut self, ui: &mut egui::Ui, p: &Palette) {
        let t = self.tr.tr;
        ui::section_header(ui, p, Icon::Keyboard, t.sec_controls);
        ui.add_space(10.0);
        // Sub-page switch, mirroring Snipaste: global hotkeys / in-app hotkeys /
        // mouse behaviour.
        let subs: [(ControlsSub, &str); 3] = [
            (ControlsSub::Global, t.ctl_sub_global),
            (ControlsSub::AppKeys, t.ctl_sub_app),
            (ControlsSub::Mouse, t.ctl_sub_mouse),
        ];
        if let Some(sub) = ui::segmented(ui, p, self.controls_sub, &subs) {
            self.controls_sub = sub;
        }
        ui.add_space(12.0);
        match self.controls_sub {
            ControlsSub::Global => self.hotkeys_tab(ui, p),
            ControlsSub::AppKeys => self.app_keys_card(ui, p),
            ControlsSub::Mouse => self.mouse_card(ui, p),
        }
    }

    /// Mouse-behaviour settings for pins.
    fn mouse_card(&mut self, ui: &mut egui::Ui, p: &Palette) {
        let t = self.tr.tr;
        let ctx = ui.ctx().clone();
        ui::card(ui, p, |ui| {
            ui::section_header(ui, p, Icon::Cursor, t.ctl_mouse);
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(t.ctl_mouse_hint)
                    .size(ui::scaled(ui, 12.0))
                    .color(p.text_weak),
            );
            ui.add_space(10.0);

            ui::field_row(ui, p, t.ctl_mouse_through, |ui| {
                if ui::toggle(ui, p, &mut self.config.pin_through).changed() {
                    let _ = self.config.save();
                }
            });
        });

        // ---- bindings -----------------------------------------------------
        ui::card(ui, p, |ui| {
            ui::section_header(ui, p, Icon::Keyboard, t.ctl_gestures);
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(t.ctl_gestures_hint)
                    .size(ui::scaled(ui, 12.0))
                    .color(p.text_weak),
            );
            ui.add_space(10.0);

            // One row per action: label, modifier, button, double-click flag.
            #[allow(clippy::type_complexity)]
            let rows: [(&str, fn(&mut config::PinGestures) -> &mut config::Gesture);
                6] = [
                (t.gst_zoom, |g| &mut g.zoom),
                (t.gst_opacity, |g| &mut g.opacity),
                (t.gst_close, |g| &mut g.close),
                (t.gst_reset, |g| &mut g.reset),
                (t.gst_thumbnail, |g| &mut g.thumbnail),
                (t.gst_copy_text, |g| &mut g.copy_text),
            ];
            for (label, pick) in rows {
                ui::field_row(ui, p, label, |ui| {
                    let gesture = *pick(&mut self.config.pin_gestures);
                    let mut next = gesture;

                    let mod_label = |m: config::GestureMod| -> &'static str {
                        match m {
                            config::GestureMod::None => t.gst_none,
                            config::GestureMod::Ctrl => t.gst_ctrl,
                            config::GestureMod::Shift => t.gst_shift,
                            config::GestureMod::Alt => t.gst_alt,
                        }
                    };
                    let mut mod_picked = None;
                    egui::ComboBox::from_id_salt(("pinsight-gst-mod", label))
                        .selected_text(mod_label(gesture.modifier))
                        .width(78.0)
                        .show_ui(ui, |ui| {
                            for m in config::GestureMod::ALL {
                                if ui
                                    .selectable_label(m == gesture.modifier, mod_label(m))
                                    .clicked()
                                {
                                    mod_picked = Some(m);
                                }
                            }
                        });
                    if let Some(m) = mod_picked {
                        next.modifier = m;
                    }

                    ui.add_space(4.0);
                    ui.label(egui::RichText::new("+").color(p.text_weak));
                    ui.add_space(4.0);

                    let btn_label = |b: config::GestureButton| -> &'static str {
                        match b {
                            config::GestureButton::Wheel => t.gst_wheel,
                            config::GestureButton::Left => t.gst_left,
                            config::GestureButton::Middle => t.gst_middle,
                            config::GestureButton::Right => t.gst_right,
                        }
                    };
                    let mut btn_picked = None;
                    egui::ComboBox::from_id_salt(("pinsight-gst-btn", label))
                        .selected_text(btn_label(gesture.button))
                        .width(82.0)
                        .show_ui(ui, |ui| {
                            for b in config::GestureButton::ALL {
                                if ui
                                    .selectable_label(b == gesture.button, btn_label(b))
                                    .clicked()
                                {
                                    btn_picked = Some(b);
                                }
                            }
                        });
                    if let Some(b) = btn_picked {
                        next.button = b;
                    }

                    // A wheel gesture has no "double click", so the flag only
                    // makes sense for the three buttons.
                    if next.button != config::GestureButton::Wheel {
                        ui.add_space(6.0);
                        ui.label(
                            egui::RichText::new(t.gst_double)
                                .size(ui::scaled(ui, 11.5))
                                .color(p.text_weak),
                        );
                        if ui::toggle(ui, p, &mut next.double_click).changed() {}
                    }

                    if next != gesture {
                        *pick(&mut self.config.pin_gestures) = next;
                        let _ = self.config.save();
                    }
                });
            }

            ui.add_space(6.0);
            if ui::link_button(ui, p, Icon::Reset, t.reset).clicked() {
                self.config.pin_gestures = config::PinGestures::default();
                let _ = self.config.save();
                // Bindings are read when a pin is created, so live pins keep
                // the old table; say so rather than silently doing nothing.
                self.toast(t.gestures_new_pins_only, false);
            }
            let _ = ctx;
        });
    }

    /// The overlay shortcuts (one row per tool plus the command keys).
    fn app_keys_card(&mut self, ui: &mut egui::Ui, p: &Palette) {
        let t = self.tr.tr;
        ui::card(ui, p, |ui| {
            ui::section_header(ui, p, Icon::Keyboard, t.ctl_app_keys);
            ui.add_space(6.0);
            ui.label(
                egui::RichText::new(t.ctl_app_keys_hint)
                    .size(ui::scaled(ui, 12.0))
                    .color(p.text_weak),
            );
            ui.add_space(10.0);

            let labels: [&str; 19] = [
                t.tool_select,
                t.tool_rect,
                t.tool_ellipse,
                t.tool_arrow,
                t.tool_line,
                t.tool_pen,
                t.tool_highlight,
                t.tool_mosaic,
                t.tool_numbered,
                t.tool_text,
                t.tool_measure,
                t.tool_lasso,
                t.key_confirm,
                t.key_pin,
                t.key_copy,
                t.key_save,
                t.key_cancel,
                t.key_undo,
                t.key_redo,
            ];
            let values: Vec<String> = self
                .config
                .app_keys
                .all()
                .iter()
                .map(|(_, v)| (*v).to_string())
                .collect();
            // Which bindings appear more than once: those rows are flagged red.
            let mut dup = [false; 19];
            for i in 0..19 {
                for j in (i + 1)..19 {
                    if values[i].eq_ignore_ascii_case(&values[j]) {
                        dup[i] = true;
                        dup[j] = true;
                    }
                }
            }

            let mut commit: Option<(usize, String)> = None;
            for (i, label) in labels.iter().enumerate() {
                ui::field_row(ui, p, label, |ui| {
                    let recording = self.recording_app_key == Some(i);
                    let text = if recording {
                        t.hk_press_prompt.to_string()
                    } else {
                        values[i].clone()
                    };
                    let mut colour = p.text;
                    if dup[i] {
                        colour = p.danger;
                    }
                    ui.label(
                        egui::RichText::new(text)
                            .size(ui::scaled(ui, 13.0))
                            .color(colour),
                    );
                    if dup[i] {
                        ui.label(
                            egui::RichText::new(t.ctl_dup)
                                .size(ui::scaled(ui, 11.0))
                                .color(p.danger),
                        );
                    }
                    let button = if recording {
                        ui::link_button(ui, p, Icon::Close, t.key_cancel)
                    } else {
                        ui::link_button(ui, p, Icon::Keyboard, t.hk_press)
                    };
                    if button.clicked() {
                        self.recording_app_key = if recording { None } else { Some(i) };
                    }
                });
                ui.add_space(4.0);
            }

            // One key event per frame is enough: the recorder only lives while
            // the user is looking at it.
            if let Some(index) = self.recording_app_key {
                let mut captured = None;
                ui.input(|input| {
                    for event in &input.events {
                        if let egui::Event::Key {
                            key,
                            pressed: true,
                            modifiers,
                            ..
                        } = event
                        {
                            if *key == egui::Key::Escape {
                                captured = Some(None);
                            } else if !matches!(
                                key,
                                egui::Key::ControlLeft
                                    | egui::Key::ControlRight
                                    | egui::Key::ShiftLeft
                                    | egui::Key::ShiftRight
                                    | egui::Key::AltLeft
                                    | egui::Key::AltRight
                            ) {
                                captured = Some(Some(crate::app_keys::format(*key, modifiers)));
                            }
                        }
                    }
                });
                match captured {
                    Some(None) => {
                        self.recording_app_key = None;
                        self.toast(t.hk_cancelled, false);
                    }
                    Some(Some(text)) => {
                        self.recording_app_key = None;
                        commit = Some((index, text));
                    }
                    None => {}
                }
            }

            if let Some((index, text)) = commit {
                let duplicate = self
                    .config
                    .app_keys
                    .all()
                    .iter()
                    .enumerate()
                    .any(|(i, (_, v))| i != index && v.eq_ignore_ascii_case(&text));
                if duplicate {
                    self.toast(t.hk_duplicate, true);
                } else {
                    let slot = match index {
                        0 => &mut self.config.app_keys.tool_select,
                        1 => &mut self.config.app_keys.tool_rect,
                        2 => &mut self.config.app_keys.tool_ellipse,
                        3 => &mut self.config.app_keys.tool_arrow,
                        4 => &mut self.config.app_keys.tool_line,
                        5 => &mut self.config.app_keys.tool_pen,
                        6 => &mut self.config.app_keys.tool_highlight,
                        7 => &mut self.config.app_keys.tool_mosaic,
                        8 => &mut self.config.app_keys.tool_numbered,
                        9 => &mut self.config.app_keys.tool_text,
                        10 => &mut self.config.app_keys.tool_measure,
                        11 => &mut self.config.app_keys.tool_lasso,
                        12 => &mut self.config.app_keys.confirm,
                        13 => &mut self.config.app_keys.pin,
                        14 => &mut self.config.app_keys.copy,
                        15 => &mut self.config.app_keys.save,
                        16 => &mut self.config.app_keys.cancel,
                        17 => &mut self.config.app_keys.undo,
                        _ => &mut self.config.app_keys.redo,
                    };
                    *slot = text;
                    let _ = self.config.save();
                }
            }

            // ---- window shortcuts ----------------------------------------
            // These are fixed rather than editable: they mirror what every
            // tabbed app binds (Cmd/Ctrl+1…5, Cmd/Ctrl+F) and need to stay
            // predictable. Listed here anyway, because a shortcut nobody can
            // find is a shortcut that does not exist.
            ui.add_space(10.0);
            ui.separator();
            ui.add_space(8.0);
            ui.label(
                egui::RichText::new(t.ctl_window_keys)
                    .size(ui::scaled(ui, 12.0))
                    .color(p.text_weak),
            );
            ui.add_space(6.0);
            let modifier = if cfg!(target_os = "macos") {
                "Cmd"
            } else {
                "Ctrl"
            };
            let rows: [(&str, String); 6] = [
                (t.nav_capture, format!("{modifier}+1")),
                (t.nav_history, format!("{modifier}+2")),
                (t.nav_pins, format!("{modifier}+3")),
                (t.nav_gif, format!("{modifier}+4")),
                (t.nav_settings, format!("{modifier}+5")),
                (t.hist_search_short, format!("{modifier}+F")),
            ];
            for (label, keys) in rows {
                ui::field_row(ui, p, label, |ui| {
                    ui.label(
                        egui::RichText::new(keys)
                            .monospace()
                            .size(ui::scaled(ui, 12.0))
                            .color(p.text_weak),
                    );
                });
            }
        });
    }

    /// Whether any MCP transport is enabled (and actually serving) right now.
    ///
    /// A stdio handle that has been switched off is dropped immediately; the
    /// config flag is the single source of truth for what the UI claims. This
    /// is what keeps the header pill from showing "MCP on" after the switch
    /// was turned off.
    fn mcp_active(&self) -> bool {
        self.mcp_stdio_active() || self.mcp_http.is_some()
    }

    /// True only when the stdio listener is both enabled and running.
    fn mcp_stdio_active(&self) -> bool {
        self.config.mcp_enabled && self.mcp_handle.is_some()
    }

    /// One line describing the MCP transports, for the About tab.
    fn mcp_status_line(&self) -> String {
        let t = self.tr.tr;
        let mut parts: Vec<String> = Vec::new();
        if self.mcp_stdio_active() {
            parts.push(t.mcp_status_stdio.to_string());
        }
        if let Some(http) = &self.mcp_http {
            parts.push(format!("{} · {}", t.mcp_status_http, http.url()));
        }
        if parts.is_empty() {
            t.mcp_desc_off.to_string()
        } else {
            parts.join(" · ")
        }
    }

    /// Why the AI action is dimmed, as a localised string (`""` when it can
    /// run). Kept next to the settings so the home Action Bar and the overlay
    /// pill cannot disagree about which gap they are reporting.
    fn ai_blocked_reason(&self) -> &'static str {
        let t = self.tr.tr;
        match self.config.ai.blocked_reason() {
            None => "",
            Some("off") => t.dis_ai_off,
            Some("key") => t.dis_ai_key,
            Some(_) => t.dis_ai_config,
        }
    }

    /// AI analysis (vision model) plus the MCP server switches.
    ///
    /// One tab for both because they are the same story from the user's side:
    /// "let a model understand my screenshots" — either PinSight calls the
    /// model (AI analysis) or the model calls PinSight (MCP).
    fn ai_tab(&mut self, ui: &mut egui::Ui, p: &Palette) {
        let t = self.tr.tr;

        // ---- "What does AI actually do?" -------------------------------
        // The single most common misread of this feature is that "AI
        // analysis" means PinSight will act on the screenshot. It will not:
        // it sends the image to a vision model and returns a copyable answer.
        // Say that in one sentence, plus the privacy and cost boundary, before
        // any API fields — matching how a permission sheet leads with purpose.
        ui::card(ui, p, |ui| {
            ui::section_header(ui, p, Icon::Ai, t.sec_ai);
            ui.add_space(8.0);
            ui.label(
                egui::RichText::new(t.ai_purpose)
                    .size(ui::scaled(ui, 12.0))
                    .color(p.text),
            );
            ui.add_space(6.0);
            for line in [t.ai_privacy, t.ai_billing] {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("•").color(p.accent));
                    ui.label(
                        egui::RichText::new(line)
                            .size(ui::scaled(ui, 11.5))
                            .color(p.text_weak),
                    );
                });
            }
            ui.add_space(6.0);
            // Three ready-made questions remove the blank-prompt problem: a
            // user who is unsure what to type can click one and see value.
            ui.label(
                egui::RichText::new(t.ai_examples)
                    .size(ui::small_size(ui))
                    .color(p.text_weak),
            );
            ui.horizontal_wrapped(|ui| {
                for prompt in [t.ai_ex_what, t.ai_ex_error, t.ai_ex_extract] {
                    if ui::button(ui, p, prompt).clicked() {
                        self.config.ai.prompt = prompt.to_string();
                        let _ = self.config.save();
                    }
                }
            });
        });

        ui.add_space(12.0);

        // ---- Setup card: only while there is nothing to call -------------
        // An unconfigured AI tab used to be a wall of disabled fields. This
        // card says what to do in three steps; the fields remain below for
        // people who already know what they are doing.
        if !self.config.ai.is_configured() {
            ui::card(ui, p, |ui| {
                ui.label(
                    egui::RichText::new(t.ai_setup_title)
                        .size(ui::scaled(ui, 13.0))
                        .strong()
                        .color(p.text),
                );
                ui.add_space(6.0);
                ui::step_row(ui, p, 1, t.ai_setup_step1);
                ui::step_row(ui, p, 2, t.ai_setup_step2);
                ui::step_row(ui, p, 3, t.ai_setup_step3);
                ui.add_space(6.0);
                if ui::button(ui, p, t.ai_setup_local).clicked() {
                    // Local-first: Ollama's default endpoint, OpenAI protocol.
                    self.config.ai.base_url = "http://127.0.0.1:11434/v1".into();
                    self.config.ai.model = "llava".into();
                    self.config.ai.provider = "openai".into();
                    self.config.ai.api_key.clear();
                    self.ai_test_result = None;
                    let _ = self.config.save();
                }
            });
            ui.add_space(12.0);
        }

        ui::card(ui, p, |ui| {
            ui::section_header(ui, p, Icon::Settings, t.ai_preset);
            ui.add_space(8.0);

            ui::field_row(ui, p, t.ai_enabled, |ui| {
                if ui::toggle(ui, p, &mut self.config.ai.enabled).changed() {
                    let _ = self.config.save();
                }
            });

            // Provider presets fill in protocol + base URL + model; "Custom"
            // leaves the three fields as the user typed them. The protocol
            // travels with the row so Claude / Gemini are not sent to
            // `/chat/completions`.
            ui::field_row(ui, p, t.ai_preset, |ui| {
                let current = crate::ai::preset_for_base_url(&self.config.ai.base_url)
                    .map(|p| p.label)
                    .unwrap_or("Custom");
                egui::ComboBox::from_id_salt("pinsight-ai-preset")
                    .selected_text(current)
                    .width(292.0)
                    .show_ui(ui, |ui| {
                        for preset in crate::ai::PRESETS {
                            // "Custom" has no values: picking it keeps
                            // whatever the user already typed.
                            if !preset.is_custom()
                                && ui
                                    .selectable_label(current == preset.label, preset.label)
                                    .clicked()
                            {
                                self.config.ai.provider = preset.provider.key().to_string();
                                self.config.ai.base_url = preset.base_url.to_string();
                                self.config.ai.model = preset.model.to_string();
                                self.ai_test_result = None;
                                let _ = self.config.save();
                            }
                        }
                    });
            });

            // The protocol is shown separately so a hand-typed gateway can say
            // which of the three request shapes to speak without guessing.
            ui::field_row(ui, p, t.ai_protocol, |ui| {
                let current = self.config.ai.protocol();
                egui::ComboBox::from_id_salt("pinsight-ai-protocol")
                    .selected_text(current.label())
                    .width(292.0)
                    .show_ui(ui, |ui| {
                        for provider in crate::ai::Provider::ALL {
                            if ui
                                .selectable_label(current == provider, provider.label())
                                .clicked()
                            {
                                self.config.ai.provider = provider.key().to_string();
                                self.ai_test_result = None;
                                let _ = self.config.save();
                            }
                        }
                    });
            });

            ui::field_row(ui, p, t.ai_base_url, |ui| {
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut self.config.ai.base_url)
                            .desired_width(220.0)
                            .hint_text(t.ai_base_url_hint),
                    )
                    .changed()
                {
                    let _ = self.config.save();
                }
            });
            if let Some(problem) = crate::ai::url_problem(&self.config.ai.base_url) {
                ui.label(
                    egui::RichText::new(problem)
                        .size(ui::scaled(ui, 11.0))
                        .color(p.warn),
                );
            }

            ui::field_row(ui, p, t.ai_api_key, |ui| {
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut self.config.ai.api_key)
                            .password(true)
                            .desired_width(180.0)
                            .hint_text(t.ai_api_key_hint),
                    )
                    .changed()
                {
                    let _ = self.config.save();
                }
            });

            ui::field_row(ui, p, t.ai_model, |ui| {
                if ui
                    .add(egui::TextEdit::singleline(&mut self.config.ai.model).desired_width(200.0))
                    .changed()
                {
                    let _ = self.config.save();
                }
            });

            ui::field_row(ui, p, t.ai_prompt, |ui| {
                if ui
                    .add(
                        egui::TextEdit::multiline(&mut self.config.ai.prompt)
                            .desired_width(260.0)
                            .desired_rows(2)
                            .hint_text(t.ai_prompt_hint),
                    )
                    .changed()
                {
                    let _ = self.config.save();
                }
            });

            ui::field_row(ui, p, t.ai_max_tokens, |ui| {
                let mut value = self.config.ai.max_tokens as f32;
                if ui::slider(ui, p, &mut value, 64.0..=4096.0, 0, "").changed() {
                    self.config.ai.max_tokens = value.round() as u32;
                    let _ = self.config.save();
                }
            });

            ui::field_row(ui, p, t.ai_max_side, |ui| {
                let mut value = self.config.ai.max_side as f32;
                if ui::slider(ui, p, &mut value, 256.0..=4096.0, 0, " px").changed() {
                    self.config.ai.max_side = value.round() as u32;
                    let _ = self.config.save();
                }
            });

            ui::field_row(ui, p, t.ai_timeout, |ui| {
                let mut value = self.config.ai.timeout_secs as f32;
                if ui::slider(ui, p, &mut value, 5.0..=300.0, 0, " s").changed() {
                    self.config.ai.timeout_secs = value.round() as u32;
                    let _ = self.config.save();
                }
            });

            ui::field_row(ui, p, t.ai_include_ocr, |ui| {
                if ui::toggle(ui, p, &mut self.config.ai.include_ocr).changed() {
                    let _ = self.config.save();
                }
            });

            ui.add_space(10.0);
            ui.horizontal(|ui| {
                // Testing runs the real request against the real endpoint, with
                // a tiny generated image, so a wrong key or URL is caught here
                // instead of on the first capture.
                let testing = self.ai_test_rx.is_some();
                let can_test = self.config.ai.is_configured() && !testing;
                if ui
                    .add_enabled(
                        can_test,
                        egui::Button::new(if testing { t.ai_testing } else { t.ai_test }),
                    )
                    .on_disabled_hover_text(self.ai_blocked_reason())
                    .clicked()
                {
                    self.start_ai_test();
                }
                if let Some((ok, message)) = self.ai_test_result.as_ref() {
                    ui.label(
                        egui::RichText::new(message.as_str())
                            .size(ui::scaled(ui, 11.5))
                            .color(if *ok { p.success } else { p.danger }),
                    );
                }
            });

            ui.add_space(8.0);
            ui.label(
                egui::RichText::new(t.ai_hint)
                    .size(ui::scaled(ui, 11.5))
                    .color(p.text_weak),
            );
        });

        ui.add_space(12.0);

        // ---- MCP server ----------------------------------------------------
        ui::card(ui, p, |ui| {
            ui::section_header(ui, p, Icon::Globe, t.sec_mcp);
            ui.add_space(8.0);

            ui::field_row(ui, p, t.mcp_stdio_enabled, |ui| {
                if ui::toggle(ui, p, &mut self.config.mcp_enabled).changed() {
                    let _ = self.config.save();
                    if self.config.mcp_enabled && self.mcp_handle.is_none() {
                        // Starting now is nicer than "restart to apply": the
                        // stdio thread runs independently of the UI loop.
                        self.mcp_handle = Some(mcp::start(
                            self.ui_tx.clone(),
                            self.config.save_dir.clone(),
                            self.mcp_requests.clone(),
                            Some(self.mcp_wake.clone()),
                        ));
                        self.mcp_stdio_just_stopped = false;
                    } else if !self.config.mcp_enabled {
                        // Signal the reader loop to stop and drop the handle
                        // now, so the header pill and every client config
                        // immediately reflect "off" without a restart.
                        if let Some(handle) = self.mcp_handle.take() {
                            handle.stop();
                            self.mcp_stdio_just_stopped = true;
                        }
                    }
                }
            });
            if !self.config.mcp_enabled && self.mcp_handle.is_some() {
                // Defensive: the flag and handle must never disagree about
                // what the pill claims. Clear a stale handle if one survived.
                if let Some(handle) = self.mcp_handle.take() {
                    handle.stop();
                }
            }
            if self.mcp_stdio_just_stopped && !self.config.mcp_enabled {
                ui.label(
                    egui::RichText::new(t.mcp_stdio_off_notice)
                        .size(ui::scaled(ui, 11.0))
                        .color(p.text_weak),
                );
            }

            ui::field_row(ui, p, t.mcp_http_enabled, |ui| {
                let mut on = self.config.mcp_http_enabled;
                if ui::toggle(ui, p, &mut on).changed() {
                    self.config.mcp_http_enabled = on;
                    let _ = self.config.save();
                    if on {
                        self.start_mcp_http();
                    } else {
                        if let Some(http) = self.mcp_http.take() {
                            http.stop();
                        }
                        self.mcp_http_error = None;
                    }
                }
            });

            ui::field_row(ui, p, t.mcp_http_port, |ui| {
                let mut value = self.config.mcp_http_port as f32;
                if ui::slider(ui, p, &mut value, 1024.0..=65535.0, 0, "").changed() {
                    self.config.mcp_http_port = value.round() as u16;
                    let _ = self.config.save();
                    // A running listener is bound to the old port; rebinding
                    // keeps the status line below honest instead of showing a
                    // URL nothing is listening on.
                    if self.mcp_http.is_some() {
                        if let Some(http) = self.mcp_http.take() {
                            http.stop();
                        }
                        self.start_mcp_http();
                    }
                }
            });

            ui.add_space(8.0);
            let status = if let Some(http) = &self.mcp_http {
                t.mcp_http_on.replace("{url}", &http.url())
            } else if let Some(err) = &self.mcp_http_error {
                t.mcp_http_failed
                    .replace("{url}", &format!("127.0.0.1:{}", self.config.mcp_http_port))
                    + &format!(" ({err})")
            } else {
                t.mcp_http_off.to_string()
            };
            ui.label(
                egui::RichText::new(status)
                    .size(ui::scaled(ui, 11.5))
                    .color(if self.mcp_http.is_some() {
                        p.success
                    } else {
                        p.text_weak
                    }),
            );

            if let Some(token) = self.mcp_http.as_ref().map(|h| h.token.clone()) {
                ui.add_space(6.0);
                ui::field_row(ui, p, t.mcp_http_token, |ui| {
                    ui.label(
                        egui::RichText::new(&token)
                            .size(ui::scaled(ui, 11.0))
                            .monospace()
                            .color(p.text_weak),
                    );
                    if ui::icon_button(ui, p, Icon::Copy, false, t.mcp_http_token).clicked() {
                        if let Ok(mut clipboard) = arboard::Clipboard::new() {
                            let _ = clipboard.set_text(token.clone());
                            self.toast(self.tr.tr.copied, false);
                        }
                    }
                });
                ui.label(
                    egui::RichText::new(t.mcp_http_token_hint)
                        .size(ui::scaled(ui, 11.0))
                        .color(p.text_weak),
                );
            }

            ui.add_space(6.0);
            ui::field_row(ui, p, t.mcp_tools_count, |ui| {
                ui.label(
                    egui::RichText::new(mcp::tool_count().to_string())
                        .size(ui::scaled(ui, 11.5))
                        .color(p.text_weak),
                );
            });

            ui.add_space(10.0);
            ui::field_row(ui, p, t.mcp_copy_cmd, |ui| {
                if ui::link_button(ui, p, Icon::Copy, t.mcp_copy_cmd_action).clicked() {
                    let cmd = self.mcp_client_command();
                    if crate::clipboard::copy_text(&cmd).is_ok() {
                        self.toast(self.tr.tr.copied, false);
                    }
                }
            });
            ui.label(
                egui::RichText::new(t.mcp_copy_cmd_hint)
                    .size(ui::scaled(ui, 11.0))
                    .color(p.text_weak),
            );

            ui.add_space(8.0);
            ui.label(
                egui::RichText::new(t.mcp_stdio_hint)
                    .size(ui::scaled(ui, 11.5))
                    .color(p.text_weak),
            );
            ui.add_space(2.0);
            ui.label(
                egui::RichText::new(t.mcp_hint)
                    .size(ui::scaled(ui, 11.5))
                    .color(p.text_weak),
            );
        });
    }

    /// A ready-to-paste `mcpServers` entry for the endpoint that is actually
    /// running (HTTP when the toggle is on, stdio otherwise).
    fn mcp_client_command(&self) -> String {
        if self.config.mcp_http_enabled {
            if let Some(http) = &self.mcp_http {
                return serde_json::json!({
                    "mcpServers": {
                        "pinsight": {
                            "type": "http",
                            "url": http.url(),
                            "headers": {"Authorization": http.auth_header()}
                        }
                    }
                })
                .to_string();
            }
        }
        let exe = std::env::current_exe()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|_| "pinsight".to_string());
        serde_json::json!({
            "mcpServers": {
                "pinsight": {"command": exe, "args": ["--mcp"]}
            }
        })
        .to_string()
    }

    fn start_mcp_http(&mut self) {
        if self.mcp_http.is_some() {
            return;
        }
        match mcp::start_http(
            self.ui_tx.clone(),
            self.config.save_dir.clone(),
            self.config.mcp_http_port,
            self.mcp_requests.clone(),
            false,
            Some(self.mcp_wake.clone()),
        ) {
            Ok(http) => {
                self.mcp_http = Some(http);
                self.mcp_http_error = None;
            }
            Err(err) => {
                self.mcp_http_error = Some(err.to_string());
            }
        }
    }

    /// Send one throwaway image through the configured endpoint so the user can
    /// tell a working key from a broken one without taking a screenshot first.
    fn start_ai_test(&mut self) {
        if self.ai_test_rx.is_some() {
            return;
        }
        let prefs = self.config.ai.clone();
        self.ai_test_result = None;
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            // A 64×64 flat image is enough: the answer text is irrelevant, only
            // whether the endpoint accepted the request.
            let img = RgbaImage::from_pixel(64, 64, image::Rgba([90, 120, 200, 255]));
            let req = crate::ai::AiRequest {
                base_url: &prefs.base_url,
                api_key: &prefs.api_key,
                model: &prefs.model,
                prompt: "Reply with OK.",
                max_tokens: 16,
                timeout_secs: prefs.timeout_secs.min(30),
                max_side: 512,
                ocr_text: None,
                proxy: None,
                provider: prefs.protocol(),
            };
            let res = crate::ai::analyze(&img, &req);
            let _ = tx.send(res);
        });
        self.ai_test_rx = Some(rx);
    }

    /// Update checks. There is no update server of our own, so "check now"
    /// opens the releases page instead of pretending to poll an endpoint.
    fn updates_tab(&mut self, ui: &mut egui::Ui, p: &Palette) {
        let t = self.tr.tr;
        let mut check_now = false;
        let mut open_page = false;
        let mut start_download = false;
        let mut cancel_dl = false;
        let mut open_folder = false;
        // Only the Windows build has an installer button that sets this.
        #[allow(unused_mut)]
        let mut install = false;

        ui::card(ui, p, |ui| {
            ui::section_header(ui, p, Icon::Reset, t.sec_updates);
            ui.add_space(8.0);

            ui::field_row(ui, p, t.upd_on_start, |ui| {
                if ui::toggle(ui, p, &mut self.config.update_on_start).changed() {
                    let _ = self.config.save();
                }
            });

            ui::field_row(ui, p, t.upd_hours, |ui| {
                let mut value = self.config.update_hours as f32;
                if ui::slider(ui, p, &mut value, 1.0..=168.0, 0, " h").changed() {
                    self.config.update_hours = value.round() as u32;
                    let _ = self.config.save();
                }
            });

            ui::field_row(ui, p, t.upd_beta, |ui| {
                if ui::toggle(ui, p, &mut self.config.update_beta).changed() {
                    let _ = self.config.save();
                }
            });

            ui.add_space(12.0);
            ui.label(
                egui::RichText::new(t.upd_note)
                    .size(ui::scaled(ui, 12.0))
                    .color(p.text_weak),
            );
            ui.add_space(10.0);

            // Live status for the check / download, then the actions.
            match &self.update_state {
                UpdateUi::Idle => {
                    ui.label(
                        egui::RichText::new(t.upd_idle)
                            .size(ui::scaled(ui, 12.0))
                            .color(p.text_weak),
                    );
                }
                UpdateUi::Checking => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(
                            egui::RichText::new(t.upd_checking)
                                .size(ui::scaled(ui, 12.5))
                                .color(p.text),
                        );
                    });
                }
                UpdateUi::Ready => {
                    let report = self.update_report.as_ref();
                    if let Some(rel) = report.and_then(|r| r.available()) {
                        ui.label(
                            egui::RichText::new(format!("{} v{}", t.upd_available, rel.version))
                                .size(ui::scaled(ui, 13.5))
                                .strong()
                                .color(p.accent),
                        );
                    } else if let Some(report) = report {
                        ui.label(
                            egui::RichText::new(format!("{} ({})", t.upd_uptodate, report.current))
                                .size(ui::scaled(ui, 12.5))
                                .color(p.success),
                        );
                    }
                    // Offer the newest build either way — an upgrade, or a
                    // clean re-install of the current version.
                    if let Some(rel) = report.and_then(|r| r.available().or_else(|| r.newest())) {
                        match &rel.asset {
                            Some(asset) => ui.label(
                                egui::RichText::new(format!(
                                    "{} · {}",
                                    asset.name,
                                    crate::update::human_size(asset.size)
                                ))
                                .size(ui::scaled(ui, 11.5))
                                .monospace()
                                .color(p.text_weak),
                            ),
                            None => ui.label(
                                egui::RichText::new(t.upd_no_asset)
                                    .size(ui::scaled(ui, 11.5))
                                    .color(p.danger),
                            ),
                        };
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            if rel.asset.is_some()
                                && ui::primary_button(ui, p, t.upd_download).clicked()
                            {
                                start_download = true;
                            }
                            if ui::button(ui, p, t.upd_open_page).clicked() {
                                open_page = true;
                            }
                        });
                    }
                }
                UpdateUi::Downloading => {
                    let (done, total) = match &self.update_dl {
                        Some(job) => (job.done(), job.total),
                        None => (0, 0),
                    };
                    let frac = if total > 0 {
                        (done as f32 / total as f32).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    let text = format!(
                        "{} / {}",
                        crate::update::human_size(done),
                        if total > 0 {
                            crate::update::human_size(total)
                        } else {
                            "?".to_string()
                        }
                    );
                    ui.add(egui::ProgressBar::new(frac).text(text).desired_width(340.0));
                    ui.add_space(6.0);
                    if ui::button(ui, p, t.upd_cancel).clicked() {
                        cancel_dl = true;
                    }
                }
                UpdateUi::Downloaded(path) => {
                    ui.label(
                        egui::RichText::new(format!("{} {}", t.upd_downloaded, path.display()))
                            .size(ui::scaled(ui, 11.5))
                            .color(p.success),
                    );
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui::button(ui, p, t.upd_open_folder).clicked() {
                            open_folder = true;
                        }
                        #[cfg(windows)]
                        if ui::primary_button(ui, p, t.upd_install).clicked() {
                            install = true;
                        }
                    });
                }
                UpdateUi::Error(err) => {
                    ui.label(
                        egui::RichText::new(err.as_str())
                            .size(ui::scaled(ui, 12.0))
                            .color(p.danger),
                    );
                }
            }

            // ---- changelog: every published release, newest first ---------
            if let Some(report) = &self.update_report {
                if !report.releases.is_empty() {
                    ui.add_space(16.0);
                    ui.label(
                        egui::RichText::new(t.upd_changelog)
                            .size(ui::scaled(ui, 13.0))
                            .strong()
                            .color(p.text),
                    );
                    ui.label(
                        egui::RichText::new(t.upd_changelog_hint)
                            .size(ui::scaled(ui, 11.0))
                            .color(p.text_weak),
                    );
                    ui.add_space(8.0);
                    // No nested scroll areas: the settings page already scrolls,
                    // so the cards flow naturally and nothing gets clipped. The
                    // body is unindented so it does not get the vertical guide
                    // line that looked odd next to a card.
                    for (i, rel) in report.releases.iter().enumerate() {
                        let date = if rel.published_at.len() >= 10 {
                            &rel.published_at[..10]
                        } else {
                            rel.published_at.as_str()
                        };
                        let is_new = i == 0 && report.available().is_some();
                        egui::Frame::NONE
                            .fill(p.card)
                            .stroke(egui::Stroke::new(1.0, p.stroke))
                            .corner_radius(10)
                            .inner_margin(egui::Margin::symmetric(12, 8))
                            .show(ui, |ui| {
                                let id = ui.make_persistent_id(("rel", rel.version.as_str()));
                                egui::collapsing_header::CollapsingState::load_with_default_open(
                                    ui.ctx(),
                                    id,
                                    i == 0,
                                )
                                .show_header(ui, |ui| {
                                    ui.label(
                                        egui::RichText::new(format!("v{}", rel.version))
                                            .monospace()
                                            .size(ui::scaled(ui, 12.5))
                                            .strong()
                                            .color(p.text),
                                    );
                                    if is_new {
                                        let (r, _) = ui.allocate_exact_size(
                                            egui::vec2(32.0, 16.0),
                                            egui::Sense::hover(),
                                        );
                                        ui.painter().rect_filled(r, 8.0, p.accent);
                                        ui.painter().text(
                                            r.center(),
                                            egui::Align2::CENTER_CENTER,
                                            "NEW",
                                            egui::FontId::proportional(9.5),
                                            p.on_accent,
                                        );
                                    }
                                    if rel.prerelease {
                                        ui.label(
                                            egui::RichText::new("beta")
                                                .size(ui::scaled(ui, 10.0))
                                                .color(p.warn),
                                        );
                                    }
                                    ui.label(
                                        egui::RichText::new(date)
                                            .size(ui::scaled(ui, 11.0))
                                            .color(p.text_weak),
                                    );
                                })
                                .body_unindented(|ui| {
                                    ui.add_space(4.0);
                                    if rel.notes.trim().is_empty() {
                                        ui.label(
                                            egui::RichText::new(t.upd_no_notes)
                                                .size(ui::scaled(ui, 11.5))
                                                .color(p.text_weak),
                                        );
                                    } else {
                                        ui.label(
                                            egui::RichText::new(rel.notes.as_str())
                                                .size(ui::scaled(ui, 11.5))
                                                .color(p.text),
                                        );
                                    }
                                    ui.add_space(6.0);
                                    if ui::link_button(ui, p, Icon::Globe, t.upd_github_release)
                                        .clicked()
                                    {
                                        util::open_url(&rel.html_url);
                                    }
                                });
                            });
                        ui.add_space(6.0);
                    }
                }
            }

            ui.add_space(10.0);
            if ui::link_button(ui, p, Icon::Reset, t.upd_check_now).clicked() {
                check_now = true;
            }
        });

        // ---- apply the actions (borrow ends with the card) ----------------
        if check_now {
            self.begin_update_check();
        }
        if open_page {
            let url = self
                .update_report
                .as_ref()
                .and_then(|r| r.available().or_else(|| r.newest()))
                .map(|rel| rel.html_url.clone())
                .unwrap_or_else(|| crate::update::RELEASES_URL.to_string());
            util::open_url(&url);
        }
        if cancel_dl {
            if let Some(job) = &self.update_dl {
                job.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
            }
        }
        if start_download {
            // Clone the asset (and its checksum manifest) out first so no borrow
            // of the report outlives the state change below.
            let (asset, checksums) = self
                .update_report
                .as_ref()
                .and_then(|r| r.available().or_else(|| r.newest()))
                .map(|rel| (rel.asset.clone(), rel.checksums.clone()))
                .unwrap_or((None, None));
            if let Some(asset) = asset {
                let cfg = self.config.clone();
                self.update_dl = Some(crate::update::start_download(
                    cfg,
                    asset,
                    checksums,
                    crate::update::download_dir(),
                ));
                self.update_state = UpdateUi::Downloading;
            }
        }
        if open_folder {
            if let UpdateUi::Downloaded(path) = &self.update_state {
                crate::update::reveal(path);
            }
        }
        if install {
            let downloaded = match &self.update_state {
                UpdateUi::Downloaded(path) => Some(path.clone()),
                _ => None,
            };
            if let Some(path) = downloaded {
                let dest = crate::update::download_dir().join("extracted");
                match crate::update::extract(&path, &dest) {
                    Ok(src) => match crate::update::install_and_restart(&src) {
                        Ok(()) => {
                            // The helper's script relaunches once this process
                            // exits — free the slot so the fresh instance can
                            // take it (same race as `restart_app`).
                            self.instance_guard = None;
                            self.quitting = true;
                            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                        Err(err) => self.toast(err, true),
                    },
                    Err(err) => self.toast(err, true),
                }
            }
        }

        // ---- update proxy -------------------------------------------------
        ui::card(ui, p, |ui| {
            ui::section_header(ui, p, Icon::Globe, t.upd_proxy);
            ui::field_row(ui, p, t.upd_proxy_mode, |ui| {
                let modes = [
                    config::ProxyMode::System,
                    config::ProxyMode::None,
                    config::ProxyMode::Http,
                    config::ProxyMode::Socks5,
                    config::ProxyMode::Manual,
                ];
                let label = |m: config::ProxyMode| -> &'static str {
                    match m {
                        config::ProxyMode::System => t.upd_proxy_system,
                        config::ProxyMode::None => t.upd_proxy_none,
                        config::ProxyMode::Http => "HTTP",
                        config::ProxyMode::Socks5 => "SOCKS5",
                        config::ProxyMode::Manual => t.upd_proxy_manual,
                    }
                };
                let mut picked = None;
                egui::ComboBox::from_id_salt("pinsight-proxy-mode")
                    .selected_text(label(self.config.proxy_mode))
                    .width(160.0)
                    .show_ui(ui, |ui| {
                        for mode in modes {
                            if ui
                                .selectable_label(mode == self.config.proxy_mode, label(mode))
                                .clicked()
                            {
                                picked = Some(mode);
                            }
                        }
                    });
                if let Some(mode) = picked {
                    self.config.proxy_mode = mode;
                    let _ = self.config.save();
                }
            });

            if matches!(
                self.config.proxy_mode,
                config::ProxyMode::Manual | config::ProxyMode::Http | config::ProxyMode::Socks5
            ) {
                ui::field_row(ui, p, t.upd_proxy_addr, |ui| {
                    let width = (ui.available_width() - 40.0).clamp(160.0, 460.0);
                    ui.add(
                        egui::TextEdit::singleline(&mut self.config.proxy_server)
                            .desired_width(width)
                            .font(egui::TextStyle::Monospace),
                    );
                });

                ui::field_row(ui, p, t.upd_proxy_port, |ui| {
                    let mut value = self.config.proxy_port as f32;
                    if ui::slider(ui, p, &mut value, 0.0..=65535.0, 0, "").changed() {
                        self.config.proxy_port = value.round() as u16;
                        let _ = self.config.save();
                    }
                });

                ui::field_row(ui, p, t.upd_proxy_user, |ui| {
                    let width = (ui.available_width() - 40.0).clamp(160.0, 460.0);
                    ui.add(
                        egui::TextEdit::singleline(&mut self.config.proxy_user)
                            .desired_width(width),
                    );
                });

                ui::field_row(ui, p, t.upd_proxy_pass, |ui| {
                    let width = (ui.available_width() - 40.0).clamp(160.0, 460.0);
                    ui.add(
                        egui::TextEdit::singleline(&mut self.config.proxy_password)
                            .password(true)
                            .desired_width(width),
                    );
                });
            }

            ui.add_space(12.0);
            ui.add(
                egui::Label::new(
                    egui::RichText::new(t.upd_proxy_note)
                        .size(ui::scaled(ui, 12.0))
                        .color(p.text_weak),
                )
                .wrap(),
            );
        });
    }

    /// Hotkey rows. Each row can be typed into or recorded by pressing the
    /// combination, which is what most users reach for first.
    fn hotkeys_tab(&mut self, ui: &mut egui::Ui, p: &Palette) {
        let t = self.tr.tr;
        let ctx = ui.ctx().clone();
        ui::card(ui, p, |ui| {
            ui::section_header(ui, p, Icon::Keyboard, t.sec_hotkeys);
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(t.hotkeys_hint)
                    .size(ui::scaled(ui, 11.0))
                    .color(p.text_weak),
            );
            if !self.hotkeys.failures.is_empty() {
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new(t.hotkeys_conflict_hint)
                        .size(ui::scaled(ui, 11.0))
                        .color(p.danger),
                );
            }
            ui.add_space(8.0);

            let status = [
                self.hotkeys.failure_for(Action::CaptureArea),
                self.hotkeys.failure_for(Action::CaptureFull),
                self.hotkeys.failure_for(Action::PinClipboard),
                self.hotkeys.failure_for(Action::LongCapture),
                self.hotkeys.failure_for(Action::Record),
                self.hotkeys.failure_for(Action::SaveLast),
                self.hotkeys.failure_for(Action::TogglePins),
                self.hotkeys.failure_for(Action::RepeatCapture),
                self.hotkeys.failure_for(Action::PickColor),
                self.hotkeys.failure_for(Action::CaptureControl),
                self.hotkeys.failure_for(Action::AiLast),
                self.hotkeys.failure_for(Action::CaptureSelection),
            ];
            let fields: [(&mut String, &str); 12] = [
                (&mut self.hotkey_draft.capture_area, t.hk_capture_area),
                (&mut self.hotkey_draft.capture_full, t.hk_capture_full),
                (&mut self.hotkey_draft.pin_clipboard, t.hk_pin_clipboard),
                (&mut self.hotkey_draft.long_capture, t.hk_long_capture),
                (&mut self.hotkey_draft.record, t.hk_record),
                (&mut self.hotkey_draft.save_last, t.hk_save_last),
                (&mut self.hotkey_draft.toggle_pins, t.hk_toggle_pins),
                (&mut self.hotkey_draft.repeat_capture, t.hk_repeat_capture),
                (&mut self.hotkey_draft.pick_color, t.hk_pick_color),
                (&mut self.hotkey_draft.capture_control, t.hk_capture_control),
                (&mut self.hotkey_draft.ai_last, t.hk_ai_last),
                (
                    &mut self.hotkey_draft.capture_selection,
                    t.hk_capture_selection,
                ),
            ];

            // Set inside the closure (which already holds `&mut self`) and
            // applied after the loop, when the draft borrow is over.
            let mut arm_record: Option<HotkeyTarget> = None;
            for (i, (value, label)) in fields.into_iter().enumerate() {
                let failure = status[i];
                let recording = self.recording_hotkey == Some(HotkeyTarget::Main(i));
                ui::field_row(ui, p, label, |ui| {
                    if recording {
                        // Show a live highlight instead of the field so the
                        // pressed combination never lands in the text box.
                        let (rect, response) =
                            ui.allocate_exact_size(egui::vec2(150.0, 22.0), egui::Sense::click());
                        response.on_hover_text(t.hk_press_prompt);
                        ui.painter().rect_filled(rect, 6.0, p.accent_soft);
                        ui.painter().rect_stroke(
                            rect,
                            6.0,
                            egui::Stroke::new(1.5, p.accent),
                            egui::StrokeKind::Inside,
                        );
                        // A short label inside the field: the full sentence
                        // ("Press the new combination… (Esc to cancel)") ran
                        // into the Record button when unwrapped, and wrapped
                        // to three lines it overflowed a 22 px field. The long
                        // form stays one hover away on the field itself.
                        let galley = ui.painter().layout_no_wrap(
                            t.hk_press_short.to_owned(),
                            egui::FontId::proportional(11.0),
                            p.accent,
                        );
                        ui.painter().galley(
                            egui::pos2(
                                rect.center().x - galley.size().x * 0.5,
                                rect.center().y - galley.size().y * 0.5,
                            ),
                            galley,
                            p.accent,
                        );
                    } else {
                        ui.add(
                            egui::TextEdit::singleline(value)
                                .desired_width(140.0)
                                .font(egui::TextStyle::Monospace),
                        );
                    }

                    ui.add_space(4.0);
                    // A dot tells at a glance whether the binding is live.
                    let (dot, _) =
                        ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
                    let color = if failure.is_some() {
                        p.danger
                    } else {
                        p.success
                    };
                    ui.painter().circle_filled(dot.center(), 3.5, color);

                    let record = ui::link_button(ui, p, Icon::Keyboard, t.hk_press);
                    if record.clicked() {
                        arm_record = Some(HotkeyTarget::Main(i));
                    }

                    if let Some(kind) = failure {
                        let reason = match kind {
                            BindingError::InUse => t.hotkey_in_use,
                            BindingError::Invalid => t.hotkey_invalid,
                            BindingError::Backend => t.hotkey_warning,
                        };
                        ui.label(
                            egui::RichText::new(reason)
                                .size(ui::scaled(ui, 11.0))
                                .color(p.danger),
                        );
                    }
                });
            }

            if let Some(target) = arm_record {
                self.arm_hotkey_recorder(target);
            }

            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui::link_button(ui, p, Icon::Check, t.apply).clicked() {
                    self.config.hotkeys = self.hotkey_draft.clone();
                    let _ = self.config.save();
                    if self.recording_hotkey.is_some() {
                        self.disarm_hotkey_recorder();
                    } else {
                        self.hotkeys
                            .rebind(&self.config.hotkeys, &self.config.pin_groups);
                    }
                    if self.hotkeys.failures.is_empty() {
                        self.toast(self.tr.tr.hotkeys_applied, false);
                    } else {
                        let msg = self.hotkey_failure_message();
                        self.toast(msg, true);
                    }
                }
                if ui::link_button(ui, p, Icon::Reset, t.reset).clicked() {
                    self.hotkey_draft = HotkeyConfig::default();
                    self.config.hotkeys = self.hotkey_draft.clone();
                    let _ = self.config.save();
                    if self.recording_hotkey.is_some() {
                        self.disarm_hotkey_recorder();
                    } else {
                        self.hotkeys
                            .rebind(&self.config.hotkeys, &self.config.pin_groups);
                    }
                }
            });

            // Recording is handled here, after the widgets, so the press that
            // armed it is not read back as the new combination.
            if let Some(target) = self.recording_hotkey {
                self.capture_hotkey(ui, target);
            }
            let _ = ctx;
        });
    }

    /// Arm the hotkey recorder for `target`.
    ///
    /// The global hotkeys are released while the recorder is open: the OS
    /// registry hands a registered combination to *us* first, so pressing an
    /// existing binding (Ctrl+Shift+F) would start a capture and the recorder
    /// would never see the keypress. With everything unbound the keystroke
    /// reaches the window normally, and `disarm_hotkey_recorder` (or the
    /// commit path) puts the bindings back.
    fn arm_hotkey_recorder(&mut self, target: HotkeyTarget) {
        if self.recording_hotkey.is_none() {
            self.hotkeys.unbind_all();
        }
        self.recording_hotkey = Some(target);
    }

    /// Put the global hotkeys back after a recorder session ends, and clear the
    /// recorder state. Called from every exit path (bound / cancel / rejected).
    fn disarm_hotkey_recorder(&mut self) {
        self.recording_hotkey = None;
        self.hotkeys
            .rebind(&self.config.hotkeys, &self.config.pin_groups);
    }

    /// Read one key press and store it as the draft binding for `index`.
    fn capture_hotkey(&mut self, ui: &egui::Ui, target: HotkeyTarget) {
        /// What the recorder saw: nothing, a cancelled session, a key with no
        /// modifier (a mistake worth explaining), or a usable binding.
        enum Outcome {
            Nothing,
            Cancelled,
            Rejected,
            Bound(String),
        }
        let mut outcome = Outcome::Nothing;
        ui.input(|input| {
            for event in &input.events {
                let egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } = event
                else {
                    continue;
                };
                if *key == egui::Key::Escape {
                    outcome = Outcome::Cancelled;
                } else if !hotkeys::is_modifier(*key) {
                    outcome = match hotkeys::format_hotkey(modifiers, *key) {
                        Some(text) => Outcome::Bound(text),
                        None => Outcome::Rejected,
                    };
                }
            }
        });

        let text = match outcome {
            Outcome::Nothing => return,
            // Esc backs out quietly — an error toast for "I changed my mind"
            // reads like something went wrong.
            Outcome::Cancelled => {
                self.disarm_hotkey_recorder();
                self.toast(self.tr.tr.hk_cancelled, false);
                return;
            }
            Outcome::Rejected => {
                self.disarm_hotkey_recorder();
                self.toast(self.tr.tr.hk_rejected, true);
                return;
            }
            Outcome::Bound(text) => text,
        };
        // The recorder is done: release the state. The bindings themselves are
        // rebound on the last line of this function (after the new value is in
        // the config), so no code path leaves them unbound.
        self.recording_hotkey = None;
        // Refuse a combination another action already owns: both would be
        // registered, the second would fail, and the settings page would show
        // a phantom "already in use" conflict.
        let duplicate = match target {
            HotkeyTarget::Main(index) => self
                .hotkey_draft
                .all()
                .iter()
                .enumerate()
                .any(|(i, binding)| i != index && binding.eq_ignore_ascii_case(&text)),
            // A group hotkey may not collide with a main binding either.
            HotkeyTarget::Group(_) => self
                .hotkey_draft
                .all()
                .iter()
                .any(|binding| binding.eq_ignore_ascii_case(&text)),
        };
        if duplicate {
            // Nothing changed, but the recorder had released the global
            // bindings on arm — put them back before refusing.
            self.hotkeys
                .rebind(&self.config.hotkeys, &self.config.pin_groups);
            self.toast(self.tr.tr.hk_duplicate, true);
            return;
        }
        match target {
            HotkeyTarget::Main(index) => {
                let field = match index {
                    0 => &mut self.hotkey_draft.capture_area,
                    1 => &mut self.hotkey_draft.capture_full,
                    2 => &mut self.hotkey_draft.pin_clipboard,
                    3 => &mut self.hotkey_draft.long_capture,
                    4 => &mut self.hotkey_draft.record,
                    5 => &mut self.hotkey_draft.save_last,
                    6 => &mut self.hotkey_draft.toggle_pins,
                    7 => &mut self.hotkey_draft.repeat_capture,
                    8 => &mut self.hotkey_draft.pick_color,
                    9 => &mut self.hotkey_draft.capture_control,
                    10 => &mut self.hotkey_draft.ai_last,
                    11 => &mut self.hotkey_draft.capture_selection,
                    _ => &mut self.hotkey_draft.capture_area,
                };
                *field = text;
                // Apply straight away: recording a key and then hunting for an
                // Apply button is two steps where one is expected.
                self.config.hotkeys = self.hotkey_draft.clone();
                let _ = self.config.save();
                self.hotkeys
                    .rebind(&self.config.hotkeys, &self.config.pin_groups);
                if self.hotkeys.failures.is_empty() {
                    self.toast(self.tr.tr.hotkeys_applied, false);
                } else {
                    let msg = self.hotkey_failure_message();
                    self.toast(msg, true);
                }
            }
            HotkeyTarget::Group(id) => {
                if let Some(group) = self.config.pin_groups.iter_mut().find(|g| g.id == id) {
                    group.hotkey = text;
                }
                let _ = self.config.save();
                self.hotkeys
                    .rebind(&self.config.hotkeys, &self.config.pin_groups);
                if self.hotkeys.failures.is_empty() {
                    self.toast(self.tr.tr.hotkeys_applied, false);
                } else {
                    let msg = self.hotkey_failure_message();
                    self.toast(msg, true);
                }
            }
        }
        let _ = ui;
    }

    /// Build, version and runtime status.
    fn about_tab(&mut self, ui: &mut egui::Ui, p: &Palette) {
        let t = self.tr.tr;
        ui::card(ui, p, |ui| {
            ui::section_header(ui, p, Icon::Info, t.sec_about);
            ui.add_space(8.0);
            let displays = capture::monitors()
                .map(|monitors| {
                    monitors
                        .iter()
                        .map(|m| {
                            format!(
                                "{} {}×{}{}",
                                m.name,
                                m.rect.w,
                                m.rect.h,
                                if m.primary { " ★" } else { "" }
                            )
                        })
                        .collect::<Vec<_>>()
                        .join("   ")
                })
                .unwrap_or_else(|e| format!("— ({e})"));
            let rows: [(&str, String); 8] = [
                (t.version, env!("CARGO_PKG_VERSION").to_string()),
                (t.mcp_status, self.mcp_status_line()),
                (
                    t.sec_ai,
                    if self.config.ai.is_configured() {
                        format!("{} ({})", self.config.ai.model, self.config.ai.base_url)
                    } else {
                        self.ai_blocked_reason().to_string()
                    },
                ),
                (t.displays, displays),
                (
                    t.record_format,
                    if self.ffmpeg {
                        t.record_mp4.to_string()
                    } else {
                        t.record_gif.to_string()
                    },
                ),
                (
                    t.sec_hotkeys,
                    format!(
                        "{} / {} {}",
                        self.hotkeys.registered(),
                        6,
                        t.hotkeys_registered
                    ),
                ),
                (
                    t.portable_mode,
                    if config::is_portable() {
                        t.portable_yes.to_string()
                    } else {
                        t.portable_installed.to_string()
                    },
                ),
                (t.overlay_help, String::new()),
            ];
            for (label, value) in rows {
                if value.is_empty() {
                    ui.label(
                        egui::RichText::new(label)
                            .size(ui::scaled(ui, 11.0))
                            .color(p.text_weak),
                    );
                    continue;
                }
                ui::field_row(ui, p, label, |ui| {
                    ui.label(
                        egui::RichText::new(value)
                            .size(ui::scaled(ui, 11.5))
                            .color(p.text_weak),
                    );
                });
            }
        });
    }
    fn status_bar(&mut self, ui: &mut egui::Ui, p: &Palette) {
        ui.horizontal(|ui| {
            if let Some(toast) = &self.toast {
                if toast.at.elapsed() < toast_lifetime(toast.error, toast.undo.is_some()) {
                    let color = if toast.error { p.danger } else { p.success };
                    // A glyph as well as a colour: red vs green alone is
                    // invisible to a colour-blind user.
                    let (mark, _) =
                        ui.allocate_exact_size(egui::vec2(12.0, 12.0), egui::Sense::hover());
                    ui::paint_icon(
                        ui.painter(),
                        mark,
                        if toast.error {
                            Icon::Close
                        } else {
                            Icon::Check
                        },
                        color,
                        2.0,
                    );
                    ui.label(
                        egui::RichText::new(&toast.text)
                            .size(ui::scaled(ui, 11.5))
                            .color(color),
                    );
                    // Undo sits between the message and the dismiss button:
                    // the destructive action and its way back read as one
                    // unit, the way Gmail's "Conversation moved to Trash —
                    // Undo" does.
                    if toast.undo.is_some() && ui.small_button(self.tr.tr.key_undo).clicked() {
                        if let Some(undo) = self.toast.take().and_then(|t| t.undo) {
                            let restored = self.undo_delete(undo);
                            let msg = if restored > 0 {
                                format!("{} {}", restored, self.tr.tr.hist_restored)
                            } else {
                                self.tr.tr.hist_restore_failed.to_string()
                            };
                            self.toast(msg, restored == 0);
                        }
                    }
                    if ui
                        .small_button("×")
                        .on_hover_text(self.tr.tr.key_cancel)
                        .clicked()
                    {
                        self.toast = None;
                    }
                    ui.ctx().request_repaint_after(Duration::from_millis(400));
                }
            } else if !self.hotkeys.failures.is_empty() {
                let msg = self.hotkey_failure_message();
                ui.label(
                    egui::RichText::new(msg)
                        .size(ui::scaled(ui, 11.0))
                        .color(p.warn),
                );
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    egui::RichText::new(self.tr.tr.tagline)
                        .size(ui::scaled(ui, 10.5))
                        .color(p.text_weak),
                );
            });
        });
    }

    /// Upload (and downscale) an image once, then reuse the texture.
    fn texture_for(
        &mut self,
        ctx: &egui::Context,
        key: &str,
        image: &RgbaImage,
    ) -> egui::TextureHandle {
        if let Some(texture) = self.textures.get(key) {
            return texture.clone();
        }
        const MAX: u32 = 420;
        let (w, h) = (image.width().max(1), image.height().max(1));
        let scale = (MAX as f32 / w as f32).min(MAX as f32 / h as f32).min(1.0);
        let thumb = if scale < 1.0 {
            image::imageops::thumbnail(
                image,
                (w as f32 * scale).max(1.0) as u32,
                (h as f32 * scale).max(1.0) as u32,
            )
        } else {
            image.clone()
        };
        let color = egui::ColorImage::from_rgba_unmultiplied(
            [thumb.width() as usize, thumb.height() as usize],
            thumb.as_raw(),
        );
        let texture = ctx.load_texture(key.to_owned(), color, egui::TextureOptions::LINEAR);
        self.textures.insert(key.to_owned(), texture.clone());
        texture
    }
    /// Group management card shared by the empty state and the populated
    /// pin list, so the hotkey recorder is reachable before the first pin.
    fn group_card(&mut self, ui: &mut egui::Ui, p: &Palette) {
        let t = self.tr.tr;
        // ---- groups -------------------------------------------------------
        // Renaming takes over the row so the user can type in place.
        if let Some((editing, mut draft)) = self.group_rename.clone() {
            ui::field_row(ui, p, t.pin_group_rename, |ui| {
                if ui::link_button(ui, p, Icon::Check, t.ok).clicked() {
                    self.rename_group(editing, draft.clone());
                    self.group_rename = None;
                }
                if ui::link_button(ui, p, Icon::Close, t.key_cancel).clicked() {
                    self.group_rename = None;
                }
                let response = ui.add(
                    egui::TextEdit::singleline(&mut draft)
                        .hint_text(t.pin_group_name_hint)
                        .desired_width(200.0),
                );
                if response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    self.rename_group(editing, draft.clone());
                    self.group_rename = None;
                }
                // Keep the in-progress text across frames unless the rename
                // finished above (then the branch is left with None set).
                if self.group_rename.is_some() {
                    self.group_rename = Some((editing, draft));
                }
            });
        } else {
            ui::field_row(ui, p, t.pin_group_move, |ui| {
                // Right-to-left row: the action buttons come first so they end
                // up rightmost, the selector fills the space to their left.
                if ui::link_button(ui, p, Icon::Trash, t.pin_group_delete).clicked() {
                    self.delete_group(self.active_group);
                    self.toast(self.tr.tr.pin_group_deleted, false);
                }
                let hidden = self
                    .config
                    .pin_groups
                    .iter()
                    .find(|g| g.id == self.active_group)
                    .map(|g| g.hidden)
                    .unwrap_or(false);
                if ui::link_button(
                    ui,
                    p,
                    if hidden { Icon::Eye } else { Icon::EyeOff },
                    if hidden {
                        t.pin_group_show
                    } else {
                        t.pin_group_hide
                    },
                )
                .clicked()
                {
                    self.set_group_hidden(self.active_group, !hidden);
                }
                if ui::link_button(ui, p, Icon::Type, t.pin_group_rename).clicked() {
                    let name = self
                        .config
                        .pin_groups
                        .iter()
                        .find(|g| g.id == self.active_group)
                        .map(|g| g.name.clone())
                        .unwrap_or_default();
                    self.group_rename = Some((self.active_group, name));
                }
                if ui::link_button(ui, p, Icon::Layers, t.pin_group_new).clicked() {
                    self.create_group();
                    self.toast(self.tr.tr.pin_group_created, false);
                }

                let mut picked = None;
                egui::ComboBox::from_id_salt("pinsight-pin-group")
                    .selected_text(self.group_name(self.active_group))
                    .width(200.0)
                    .show_ui(ui, |ui| {
                        for group in self.config.pin_groups.clone() {
                            let label = format!(
                                "{} ({})",
                                self.group_name(group.id),
                                self.group_count(group.id)
                            );
                            if ui
                                .selectable_label(group.id == self.active_group, label)
                                .clicked()
                            {
                                picked = Some(group.id);
                            }
                        }
                    });
                if let Some(id) = picked {
                    self.active_group = id;
                }
            });
            ui.add_space(2.0);
            // Per-group global hotkey with the same click-to-record UX as the
            // main table: press Record, then the combination (Esc cancels).
            ui::field_row(ui, p, t.hk_group_hotkey, |ui| {
                let target = HotkeyTarget::Group(self.active_group);
                let current = self
                    .config
                    .pin_groups
                    .iter()
                    .find(|g| g.id == self.active_group)
                    .map(|g| g.hotkey.clone())
                    .unwrap_or_default();
                let recording = self.recording_hotkey == Some(target);
                if recording {
                    let (rect, _) =
                        ui.allocate_exact_size(egui::vec2(150.0, 22.0), egui::Sense::click());
                    ui.painter().rect_filled(rect, 6.0, p.accent_soft);
                    ui.painter().rect_stroke(
                        rect,
                        6.0,
                        egui::Stroke::new(1.5, p.accent),
                        egui::StrokeKind::Inside,
                    );
                    let galley = ui.painter().layout_no_wrap(
                        t.hk_press_prompt.to_owned(),
                        egui::FontId::proportional(11.0),
                        p.accent,
                    );
                    ui.painter().galley(
                        egui::pos2(
                            rect.center().x - galley.size().x * 0.5,
                            rect.center().y - galley.size().y * 0.5,
                        ),
                        galley,
                        p.accent,
                    );
                } else {
                    // Read-only: the value only changes through the Record
                    // button below. An editable TextEdit that drops every
                    // keystroke is just a trap for the user.
                    ui.monospace(current.as_str());
                }
                ui.add_space(4.0);
                if ui::link_button(ui, p, Icon::Keyboard, t.hk_press).clicked() {
                    self.arm_hotkey_recorder(target);
                }
                if !current.is_empty()
                    && ui::link_button(ui, p, Icon::Close, t.key_cancel).clicked()
                {
                    if let Some(group) = self
                        .config
                        .pin_groups
                        .iter_mut()
                        .find(|g| g.id == self.active_group)
                    {
                        group.hotkey.clear();
                    }
                    let _ = self.config.save();
                    self.apply_hotkey_state();
                }
            });
            ui.add_space(2.0);
            ui.label(
                egui::RichText::new(t.pin_group_hint)
                    .size(ui::scaled(ui, 11.0))
                    .color(p.text_weak),
            );
            ui.label(
                egui::RichText::new(t.pin_group_active)
                    .size(ui::scaled(ui, 11.0))
                    .color(p.text_weak),
            );
        }
    }
}

#[derive(Clone, Copy)]
#[allow(dead_code)] // SaveLast is reachable through the tray/hotkey paths
enum TileAction {
    CaptureFull,
    CaptureSelection,
    RepeatArea,
    PinClipboard,
    LongShot,
    Record,
    CaptureControl,
    /// Open the top-level window picker (a tool, not a start action).
    WindowPicker,
}

#[derive(Clone, Copy)]
enum PinAction {
    Focus,
    Through,
    Copy,
    Close,
    Group,
}

impl eframe::App for PinSightApp {
    /// Snapshot the pins still on screen so the next launch can restore them.
    /// `on_exit` only fires on a real process exit — closing to the tray keeps
    /// the pins alive and does not rewrite the snapshot.
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.persist_window_size();
        if !self.config.restore_pins_on_startup {
            crate::pin_restore::clear(&self.config.save_dir);
            return;
        }
        let pins: Vec<_> = self
            .pins
            .iter()
            .map(|p| (p.id, &*p.image, p.x, p.y, p.group, p.audio_path.clone()))
            .collect();
        if let Err(err) = crate::pin_restore::save(&self.config.save_dir, &pins) {
            tracing::warn!(%err, "could not save pins for the next launch");
        }
    }

    /// eframe calls this instead of `ui()` while the window is hidden or
    /// minimized: no paint pass runs there, so without it hotkey presses,
    /// tray clicks and background jobs would stall until the user restores
    /// the window (issue #1: "后台状态下按截图快捷键没反应").
    ///
    /// We must NOT use `RequestPaintWhileHidden` here: on Windows eframe
    /// paints that pass from a path with no winit event-loop context, which
    /// makes immediate-viewport creation (the capture overlay) panic. Instead
    /// we restore the window and let the next normal `ui()` pass handle the
    /// action, while keeping tray/job polling alive in the background.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if crate::hotkeys::has_pending() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.request_repaint();
            return;
        }

        let had_pending = self.pending_area.is_some() || self.capture.is_some();
        self.poll_tray(ctx);
        self.poll_jobs(ctx);

        // A tray action may have started a capture (pending_area/capture) that
        // needs the normal ui() pass to show the overlay.
        let needs_ui = (!had_pending && (self.pending_area.is_some() || self.capture.is_some()))
            || self.window_picker.is_some();
        if needs_ui {
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.request_repaint();
        } else {
            // Hotkeys, tray clicks and MCP requests all call `request_repaint`
            // through their own wake hooks. This timer is only a slow safety
            // net for jobs that finish without a wake (e.g. a file watcher);
            // 250 ms keeps background CPU near zero without a visible delay.
            ctx.request_repaint_after(Duration::from_millis(250));
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.last_window_size =
            ctx.input(|i| i.viewport().inner_rect.map(|r| [r.width(), r.height()]));
        self.apply_taskbar_icon(_frame);
        self.poll_jobs(&ctx);
        self.process_ui_commands(&ctx);
        self.process_pending(&ctx);
        self.handle_hotkeys(&ctx);
        self.handle_window_keys(&ctx);
        self.handle_dropped_files(&ctx);
        self.poll_pin_events();
        self.poll_upload();
        self.poll_batch_upload();
        self.poll_gif();
        self.poll_voice();
        self.poll_automation(&ctx);
        self.poll_pdf(&ctx);
        self.poll_update(&ctx);
        self.show_overlay(&ctx);
        self.show_pins(&ctx);
        self.sync_background(&ctx);
        self.poll_tray(&ctx);
        self.sync_tray_menu();
        // Relay native tray clicks (macOS / Linux) into the same command queue.
        #[cfg(not(windows))]
        crate::tray::poll_events();
        self.handle_close_request(&ctx);

        // Windows only: startup is allocation-heavy (fonts, icon atlas, GL
        // warm-up), and the driver lazily faults in GPU-driver pages on the
        // first real paint. A single early trim leaves an idle tray process
        // holding tens of MB that will never be touched again, so do one trim
        // after the first paint settles and a second shortly after, then fall
        // back to a slow 45 s cadence. On macOS/Linux `trim_working_set` is a
        // no-op (the OS manages reclaim itself), so nothing is scheduled here.
        #[cfg(windows)]
        {
            let interval = std::time::Duration::from_secs(45);
            let first_at = std::time::Duration::from_secs(8);
            let second_at = std::time::Duration::from_secs(15);
            let elapsed = self.started.elapsed();
            // Exactly one extra trim shortly after the first one.
            let due_second = self.startup_trims == 1 && elapsed >= second_at;
            if elapsed >= first_at && (self.last_trim.elapsed() >= interval || due_second) {
                self.last_trim = std::time::Instant::now();
                self.startup_trims += 1;
                util::trim_working_set();
            }
            // Keep the loop alive until the next trim is due.
            let next = if elapsed < first_at {
                first_at - elapsed
            } else if self.startup_trims < 2 && elapsed < second_at {
                second_at - elapsed
            } else {
                interval.saturating_sub(self.last_trim.elapsed())
            };
            ctx.request_repaint_after(next.max(std::time::Duration::from_millis(250)));
        }

        let mut p = Palette::current(&ctx, self.config.accent, self.config.accent_custom);
        // Liquid glass changes every custom-painted card, tile and nav pill,
        // not just egui's stock buttons. `apply()` installs the matching
        // stock-widget styling once per theme; this attaches the pre-blended
        // surface colours used by our own widgets on every frame.
        if self.config.ui_prefs.liquid_glass {
            p = p.with_glass();
        }

        // A wallpaper goes down first so every panel below paints over it.
        let wallpaper = self.has_background();
        if wallpaper {
            // Frost the surfaces so the wallpaper shows *through* them instead
            // of being hidden behind opaque cards — but keep them near-opaque:
            // heavy transparency bleeds busy photo detail behind the text and
            // wrecks legibility, which users rightly complain about. ~97 %
            // keeps a faint wallpaper tint while text stays crisp; the image
            // still reads clearly through the page margins and card gaps.
            p.card = theme::with_alpha(p.card, 248);
            p.card_hover = theme::with_alpha(p.card_hover, 252);
            self.paint_background(ui, &p);
        }
        let rail_fill = p.rail_fill();

        // One consistent, theme-matching bar in every window state. There is
        // deliberately no toggle: a system-looking caption next to our own
        // surfaces was the "old-fashioned" strip users objected to.
        egui::Panel::top("pinsight-titlebar")
            .exact_size(ui::title_bar_height(ui))
            .show_separator_line(false)
            .frame(egui::Frame::NONE.fill(rail_fill))
            .show(ui, |ui| self.custom_title_bar(ui, &p));

        egui::Panel::left("pinsight-nav")
            .exact_size(92.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(
                egui::Frame::NONE
                    .fill(rail_fill)
                    .inner_margin(egui::Margin::symmetric(8, 12)),
            )
            .show(ui, |ui| self.nav_rail(ui, &p));

        egui::Panel::bottom("pinsight-status")
            .exact_size(26.0)
            .show_separator_line(false)
            .frame(
                egui::Frame::NONE
                    .fill(rail_fill)
                    .inner_margin(egui::Margin::symmetric(14, 3)),
            )
            .show(ui, |ui| self.status_bar(ui, &p));

        egui::CentralPanel::default()
            .frame(
                egui::Frame::NONE
                    .fill(p.page_fill())
                    .inner_margin(egui::Margin::symmetric(20, 16)),
            )
            .show(ui, |ui| {
                // Fullscreen must use the whole canvas: cap the reading
                // column in a normal window, but let it fill the display in
                // fullscreen. Keeping the 720 pt cap there leaves wide empty
                // borders and cards that look pasted onto the desktop.
                let fullscreen = ui.input(|i| i.viewport().fullscreen).unwrap_or(false);
                let width = if fullscreen {
                    ui.available_width()
                } else {
                    ui.available_width().min(720.0)
                };
                let height = ui.available_height();
                ui.with_layout(egui::Layout::top_down(egui::Align::Center), |ui| {
                    ui.allocate_ui_with_layout(
                        egui::vec2(width, height),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| match self.page {
                            Page::Capture => self.capture_page(ui, &p),
                            Page::History => self.history_page(ui, &p),
                            Page::Pins => self.pins_page(ui, &p),
                            Page::Settings => self.settings_page(ui, &p),
                            Page::Gif => self.gif_page(ui, &p),
                        },
                    );
                });
            });

        self.show_color_picker(&ctx, &p);
        self.show_job_huds(&ctx, &p);
        self.show_config_move_dialog(&ctx, &p);
        self.show_window_picker(&ctx, &p);
        self.show_qr_generator(&ctx, &p);
        self.show_trim_dialog(&ctx, &p);

        // Frameless resize grips are interaction-only (no painting) and must
        // be registered after the panels so they sit on top at the edges.
        self.window_resize_grips(ui);

        if let Some(toast) = &self.toast {
            if toast.at.elapsed() > toast_lifetime(toast.error, toast.undo.is_some()) {
                self.toast = None;
            } else {
                ctx.request_repaint_after(Duration::from_millis(400));
            }
        }
    }
}

/// Whether the taskbar is drawn dark, i.e. whether a white tray icon reads
/// better than the colour one. Mirrors what Explorer itself asks for.
#[cfg(windows)]
fn taskbar_is_dark() -> bool {
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_READ, REG_DWORD, RegCloseKey, RegOpenKeyExW, RegQueryValueExW,
    };
    use windows::core::HSTRING;

    let path = HSTRING::from(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    let mut key = HKEY::default();
    unsafe {
        if RegOpenKeyExW(HKEY_CURRENT_USER, &path, Some(0), KEY_READ, &mut key).is_err() {
            return true;
        }
        let name = HSTRING::from("SystemUsesLightTheme");
        let mut value = 0u32;
        let mut size = std::mem::size_of::<u32>() as u32;
        let mut kind = REG_DWORD;
        let status = RegQueryValueExW(
            key,
            &name,
            None,
            Some(&mut kind),
            Some(&mut value as *mut u32 as *mut u8),
            Some(&mut size),
        );
        let _ = RegCloseKey(key);
        // Missing value: assume dark, the Windows default.
        status.is_err() || value == 0
    }
}

/// Localised description for one `$date$` code in the naming panel.
fn naming_code_desc(code: &str, t: &crate::i18n::Strings) -> &'static str {
    match code {
        "yyyy" => t.nm_yyyy,
        "yy" => t.nm_yy,
        "MMMM" => t.nm_MMMM,
        "MMM" => t.nm_MMM,
        "MM" => t.nm_MM,
        "M" => t.nm_M,
        "dddd" => t.nm_dddd,
        "ddd" => t.nm_ddd,
        "dd" => t.nm_dd,
        "d" => t.nm_d,
        "HH" => t.nm_HH,
        "H" => t.nm_H,
        "hh" => t.nm_hh,
        "h" => t.nm_h,
        "mm" => t.nm_mm,
        "m" => t.nm_m,
        "ss" => t.nm_ss,
        "s" => t.nm_s,
        "SSS" => t.nm_SSS,
        "A" => t.nm_A,
        _ => "",
    }
}

/// Localised description for one `%variable%`.
fn naming_var_desc(name: &str, t: &crate::i18n::Strings) -> &'static str {
    match name {
        "os" => t.nm_os,
        "computername" => t.nm_computername,
        "username" => t.nm_username,
        "userprofile" => t.nm_userprofile,
        "title" => t.nm_title,
        "title:50" => t.nm_title_cap,
        _ => "",
    }
}

/// Human-readable age of the last capture: "12s ago", "3 min ago", "2 h ago".
/// The old code printed raw seconds ("3600s"), which stopped meaning anything
/// after the first minute.
/// Consume a bare `Cmd`/`Ctrl` + `key` press.
///
/// `InputState::consume_key` uses `Modifiers::matches_logically`, which
/// *ignores extra Shift and Alt*. That is what you want for "Cmd+S" in a text
/// field, but here it would make `Ctrl+Shift+F` — the global full-screen
/// capture hotkey — also fire `Ctrl+F`, and `Ctrl+Shift+1` fire `Ctrl+1`. The
/// modifiers therefore have to match exactly: this is a navigation shortcut,
/// not a text-field command.
fn consume_command_key(input: &mut egui::InputState, key: egui::Key) -> bool {
    let pattern = egui::Modifiers::COMMAND;
    let mut hit = false;
    input.events.retain(|event| {
        let matched = matches!(
            event,
            egui::Event::Key {
                key: pressed_key,
                modifiers,
                pressed: true,
                ..
            } if *pressed_key == key && modifiers.matches_exact(pattern)
        );
        hit |= matched;
        !matched
    });
    hit
}

/// Hover text for a navigation entry: its full page title plus the in-window
/// shortcut that reaches it, so the binding is discoverable without a
/// settings trip. `Modifiers::COMMAND` is Ctrl on Windows/Linux and Cmd on
/// macOS — the same value the handler matches, so the label cannot drift.
fn nav_tooltip(title: &str, digit: u8) -> String {
    let modifier = if cfg!(target_os = "macos") {
        "Cmd"
    } else {
        "Ctrl"
    };
    format!("{title}  ({modifier}+{digit})")
}

fn relative_age(elapsed: Duration, t: &crate::i18n::Strings) -> String {
    let secs = elapsed.as_secs();
    if secs < 60 {
        t.ago_seconds.replace("{n}", &secs.to_string())
    } else if secs < 3600 {
        t.ago_minutes.replace("{n}", &(secs / 60).to_string())
    } else if secs < 86_400 {
        t.ago_hours.replace("{n}", &(secs / 3600).to_string())
    } else {
        // The gallery's hover tooltip reads ages for a folder that can hold
        // months of captures: "1080 h ago" is not a unit anyone thinks in.
        t.ago_days.replace("{n}", &(secs / 86_400).to_string())
    }
}

fn non_empty_path(text: &str) -> Option<PathBuf> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(PathBuf::from(trimmed))
    }
}

fn load_image(path: Option<&std::path::Path>, base64: Option<&str>) -> anyhow::Result<RgbaImage> {
    if let Some(path) = path {
        return Ok(image::open(path)?.to_rgba8());
    }
    let Some(data) = base64 else {
        anyhow::bail!("no image data supplied");
    };
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data)
        .map_err(|e| anyhow::anyhow!("invalid base64: {e}"))?;
    Ok(image::load_from_memory(&bytes)?.to_rgba8())
}

fn copy_to_clipboard(config: &Config, image: &RgbaImage) -> anyhow::Result<()> {
    let result = crate::clipboard::copy_capture(config, image);
    if result.is_ok() && config.capture_sound_copy {
        util::play_notification(config.sound_file.as_deref());
    }
    result
}

fn clipboard_image() -> anyhow::Result<RgbaImage> {
    let mut clipboard = arboard::Clipboard::new()?;
    let data = clipboard.get_image()?;
    RgbaImage::from_raw(
        data.width as u32,
        data.height as u32,
        data.bytes.into_owned(),
    )
    .ok_or_else(|| anyhow::anyhow!("clipboard image has an invalid buffer size"))
}

/// Plain text on the clipboard, if any.
fn clipboard_text() -> Option<String> {
    let mut clipboard = arboard::Clipboard::new().ok()?;
    clipboard.get_text().ok()
}

/// Whether a dropped file looks like something this app can open. Checked by
/// extension — the same set the gallery lists — because the point is to reject
/// a folder or a PDF before spending a decode on it.
fn is_image_file(path: &std::path::Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .is_some_and(|e| {
            matches!(
                e.as_str(),
                "png" | "jpg" | "jpeg" | "webp" | "bmp" | "tif" | "tiff" | "gif"
            )
        })
}

/// Heuristic: the clipboard holds one line that names an existing file.
fn looks_like_file_path(text: &str) -> bool {
    let trimmed = text.trim();
    !trimmed.is_empty()
        && !trimmed.contains('\n')
        && trimmed.len() <= 260
        && std::path::Path::new(trimmed).is_file()
}

fn encode_png_base64(image: &RgbaImage) -> anyhow::Result<String> {
    let mut cursor = std::io::Cursor::new(Vec::new());
    image.write_to(&mut cursor, image::ImageFormat::Png)?;
    Ok(base64::engine::general_purpose::STANDARD.encode(cursor.into_inner()))
}

fn record_ffmpeg() -> bool {
    std::process::Command::new("ffmpeg")
        .arg("-version")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Local-midnight timestamp for the day `days_ago` before today.
    fn stamp_days_ago(days_ago: i64) -> std::time::SystemTime {
        use chrono::{Local, TimeZone};
        let day = Local::now().date_naive() - chrono::Duration::days(days_ago);
        let noon = day.and_hms_opt(12, 0, 0).expect("noon is a valid time");
        let stamp = Local
            .from_local_datetime(&noon)
            .single()
            .expect("ambiguous local noon");
        std::time::UNIX_EPOCH + Duration::from_secs(stamp.timestamp() as u64)
    }

    #[test]
    fn a_hotkey_recorder_owns_the_keyboard_while_it_is_open() {
        // While a recorder is waiting for the new combination, no global
        // hotkey may fire: Ctrl+Shift+F would start a full-screen capture and
        // swallow the keypress the recorder is waiting for (issue #1 report).
        assert!(recorder_owns_input(true, false));
        assert!(recorder_owns_input(false, true));
        assert!(recorder_owns_input(true, true));
        // With no recorder open the shortcuts behave normally.
        assert!(!recorder_owns_input(false, false));
    }

    #[test]
    fn the_gallery_buckets_captures_by_local_day() {
        let now = std::time::SystemTime::now();
        assert_eq!(history_bucket(now, now), HistoryBucket::Today);
        assert_eq!(
            history_bucket(stamp_days_ago(1), now),
            HistoryBucket::Yesterday
        );
        assert_eq!(
            history_bucket(stamp_days_ago(3), now),
            HistoryBucket::ThisWeek
        );
        assert_eq!(
            history_bucket(stamp_days_ago(14), now),
            HistoryBucket::ThisMonth
        );
        assert_eq!(
            history_bucket(stamp_days_ago(90), now),
            HistoryBucket::Older
        );
    }

    #[test]
    fn a_future_timestamp_does_not_panic_or_claim_to_be_old() {
        // A capture folder synced from a machine with a fast clock: the age
        // maths must not underflow, and "today" is the honest bucket.
        let now = std::time::SystemTime::now();
        let future = now + Duration::from_secs(3600);
        assert_eq!(history_bucket(future, now), HistoryBucket::Today);
    }

    #[test]
    fn relative_age_switches_unit_at_each_boundary() {
        let t = crate::i18n::Strings::get(crate::i18n::Lang::En);
        assert_eq!(relative_age(Duration::from_secs(5), t), "5s ago");
        assert_eq!(relative_age(Duration::from_secs(90), t), "1 min ago");
        assert_eq!(relative_age(Duration::from_secs(7200), t), "2 h ago");
        // The unit that was missing: an old capture used to read "1080 h ago".
        assert_eq!(
            relative_age(Duration::from_secs(45 * 86_400), t),
            "45 d ago"
        );
    }

    /// Build an `InputState` carrying one key event, then run a consumer over it.
    fn press(key: egui::Key, modifiers: egui::Modifiers, consume: bool) -> bool {
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(egui::RawInput::default(), |_| {});
        // egui asserts that the texture deltas are drained, not dropped.
        out.textures_delta.clear();
        ctx.input_mut(|i| {
            i.events.push(egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers,
            });
            if consume {
                consume_command_key(i, key)
            } else {
                // A plain logical match, for the negative control below.
                i.consume_key(egui::Modifiers::COMMAND, key)
            }
        })
    }

    #[test]
    fn window_shortcuts_need_exactly_the_command_modifier() {
        // `Ctrl+1` (or Cmd+1) navigates…
        assert!(press(egui::Key::Num1, egui::Modifiers::COMMAND, true));
        // …but `Ctrl+Shift+1` must not, or every shifted shortcut would also
        // switch page.
        assert!(!press(
            egui::Key::Num1,
            egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
            true
        ));
        // Same for `Ctrl+Alt+1`.
        assert!(!press(
            egui::Key::Num1,
            egui::Modifiers::COMMAND | egui::Modifiers::ALT,
            true
        ));
        // A bare `1` is typing, not navigation.
        assert!(!press(egui::Key::Num1, egui::Modifiers::NONE, true));

        // This is the bug the exact match fixes: `Ctrl+Shift+F` is the global
        // full-screen capture hotkey, and a logical match would also run
        // "find", switching page to History in the middle of a capture.
        assert!(
            press(
                egui::Key::F,
                egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
                false,
            ),
            "egui's logical match does fire on Ctrl+Shift+F — that is why we do not use it"
        );
        assert!(!press(
            egui::Key::F,
            egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
            true
        ));
        // …while the plain combination still works.
        assert!(press(egui::Key::F, egui::Modifiers::COMMAND, true));
    }

    #[test]
    fn dropped_files_are_checked_by_extension() {
        use std::path::Path;
        // Everything the gallery can list is openable when dropped…
        for name in [
            "a.png", "b.JPG", "c.jpeg", "d.webp", "e.BMP", "f.tif", "g.tiff", "h.gif",
        ] {
            assert!(is_image_file(Path::new(name)), "{name} should be accepted");
        }
        // …and everything else is rejected before a decode is attempted.
        for name in [
            "notes.txt",
            "report.pdf",
            "clip.mp4",
            "noext",
            "archive.zip",
        ] {
            assert!(!is_image_file(Path::new(name)), "{name} should be rejected");
        }
    }

    #[test]
    fn grid_focus_steps_by_one_and_by_a_row_and_never_leaves_the_list() {
        // First arrow press lands on the newest capture, whichever direction.
        assert_eq!(grid_focus(None, 10, 4, false, true, false, false), 0);
        assert_eq!(grid_focus(None, 10, 4, true, false, false, false), 0);
        // Left / right walk one tile at a time…
        assert_eq!(grid_focus(Some(0), 10, 4, false, true, false, false), 1);
        assert_eq!(grid_focus(Some(3), 10, 4, true, false, false, false), 2);
        // …up / down a whole row, where the row is whatever fits on screen.
        assert_eq!(grid_focus(Some(5), 10, 4, false, false, true, false), 1);
        assert_eq!(grid_focus(Some(1), 10, 4, false, false, false, true), 5);
        // Edges clamp instead of wrapping or going out of bounds.
        assert_eq!(grid_focus(Some(0), 10, 4, true, false, false, false), 0);
        assert_eq!(grid_focus(Some(9), 10, 4, false, true, false, false), 9);
        assert_eq!(grid_focus(Some(0), 10, 4, false, false, true, false), 0);
        assert_eq!(grid_focus(Some(9), 10, 4, false, false, false, true), 9);
    }

    #[test]
    fn grid_focus_survives_a_list_that_shrank_under_it() {
        // A delete or a narrower search can leave the cursor past the end.
        assert_eq!(grid_focus(Some(40), 3, 4, false, true, false, false), 2);
        assert_eq!(grid_focus(Some(40), 3, 4, false, false, true, false), 2);
        // An empty grid can never hand back an index that does not exist.
        assert_eq!(grid_focus(Some(0), 0, 4, false, true, false, false), 0);
        // A one-column window still steps one tile per down press.
        assert_eq!(grid_focus(Some(0), 10, 1, false, false, false, true), 1);
    }

    #[test]
    fn every_bucket_has_a_label_in_every_language() {
        for lang in crate::i18n::Lang::ALL {
            let t = crate::i18n::Strings::get(lang);
            for bucket in [
                HistoryBucket::Today,
                HistoryBucket::Yesterday,
                HistoryBucket::ThisWeek,
                HistoryBucket::ThisMonth,
                HistoryBucket::Older,
            ] {
                assert!(
                    !bucket_label(bucket, t).is_empty(),
                    "missing label for {bucket:?} in {lang:?}"
                );
            }
        }
    }
}
