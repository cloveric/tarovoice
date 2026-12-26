use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use chrono::Utc;
use egui::TextureHandle;
use tokio::runtime::Runtime;
use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};
use uuid::Uuid;

use qingyu_core::{
    check_latest_release, download_and_verify_asset, env_update_api_base, has_query_or_userinfo, is_valid_model_dir,
    set_interface_language, should_auto_check, ui_text,
    ui_text_fmt, ASREngineMode, ASRError, AppPalette, AppSettings, AppearanceMode, AssociationItem,
    AssociationRule, CandidateItem, CandidateSession, CandidateStyle, ChineseFormatter,
    CloudASRConfig, CommitStyle, CredentialStorageMode, DictationAction, DictationPipeline, EditKind, EditPair, EditResult,
    EngineEndpoint, EngineHealth, EngineLocation, FocusGuard, FocusTarget, FormatOutput, HUDPosition,
    HistoryRecord, CustomHotkey, HotkeyPreset, ImportPreviewResult, InsertionDecision, InterfaceLanguage,
    LearnedCorrection, LexiconCategory, LexiconDoubt, LexiconEntry, LexiconStore, LocalASRInstallation, LocalLLMProbeResult,
    LocalQwenASRClient, LocalServiceState, OpenAICompatibleLLMRewriteProvider, PearlColour, PendingDraft, ProcessTextRequest,
    ReleaseInfo, RewriteError, RewritePresetCatalog, RewriteProviderConfig, RewriteResult,
    RewriteTestOutcome, RewriteTriggerMode, RuleSessionOptions, SceneMode, SecretSlot, SecretStore,
    StoreSnapshot, TextDiff, UiPreferences, UpdateCheckError, VolcengineAuthMode, RELEASE_PAGE_URL,
};
use qingyu_platform::{
    all_monitors, clear_tray_captured_window, current_monitor_work_area, current_process_id,
    default_secret_store, detect_windows_install_dir, is_app_autostart_enabled,
    is_persistent_store_available, is_shell_taskbar_window, last_external_foreground_window,
    launch_windows_silent_installer, open_folder, open_system_mic_settings, open_url,
    request_show_main_window, set_app_autostart, system_prefers_dark, take_tray_captured_window,
    wake_window_paint, AudioRecorder, CaretRange, EditObserver, FocusSnapshot, HotkeyEvent,
    HotkeyManager, InjectionOutcome, LocalServiceController, MicPermissionStatus, MonitorInfo,
    NativeWindowId, RecordedAudio, SystemTray, TextInjector, TrayEvent,
};

use crate::fonts::LOCAL_WORKER_PY;
use crate::icons::Icon;
use crate::learning::{LearningNews, LearningNotice};
use crate::theme::Theme;
use crate::widgets::{extract_host, is_loopback_host};

pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
const MAX_UNDO_STEPS: usize = 20;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum AppTab {
    #[default]
    Sandbox,
    Shortcuts,
    Lexicon,
    Modes,
    Engines,
    Theme,
    History,
    Permissions,
}

impl AppTab {
    pub const ALL: [Self; 8] = [
        Self::Sandbox,
        Self::Shortcuts,
        Self::Lexicon,
        Self::Modes,
        Self::Engines,
        Self::Theme,
        Self::History,
        Self::Permissions,
    ];

    pub fn title(self) -> String {
        match self {
            Self::Sandbox => ui_text("试写与浮窗"),
            Self::Shortcuts => ui_text("快捷键与翻译"),
            Self::Lexicon => ui_text("行为联想及词库"),
            Self::Modes => ui_text("场景与排版"),
            Self::Engines => ui_text("识别与润色"),
            Self::Theme => ui_text("主题"),
            Self::History => ui_text("历史记录"),
            Self::Permissions => ui_text("权限与隐私"),
        }
    }

    pub fn icon(self) -> Icon {
        match self {
            Self::Sandbox => Icon::Sandbox,
            Self::Shortcuts => Icon::Keyboard,
            Self::Lexicon => Icon::Lexicon,
            Self::Modes => Icon::Modes,
            Self::Engines => Icon::Engines,
            Self::Theme => Icon::Theme,
            Self::History => Icon::History,
            Self::Permissions => Icon::Permissions,
        }
    }
}

/// What is folded away under one line on the page of words.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LexiconFold {
    Suggestions,
    Words(LexiconCategory),
    Rules,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LauncherState {
    #[default]
    Closed,
    Compact,
    Expanded,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HUDDrawer {
    Changes,
    Suggestions,
    Alternatives,
    Associations,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HUDErrorKind {
    NoMicrophone,
    EngineUnavailable,
    Timeout,
    EmptyTranscript,
    InjectionFailed,
    Generic,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HUDErrorInfo {
    pub kind: HUDErrorKind,
    pub title: String,
    pub message: String,
    pub location: EngineLocation,
    pub can_retry_audio: bool,
    pub can_retry_recording: bool,
    pub can_open_mic_settings: bool,
    pub can_recheck_engine: bool,
    pub preserved_text: Option<String>,
}

#[derive(Clone, Debug)]
pub struct FocusMismatchPrompt {
    pub text: String,
    pub raw_text: String,
    pub style: CandidateStyle,
    pub session: CandidateSession,
    pub expected: FocusSnapshot,
    pub actual: FocusSnapshot,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FocusMismatchResolution {
    ReturnToExpected,
    InsertIntoActual,
    CopyOnly,
}

#[derive(Clone, Debug)]
pub struct CommittedToast {
    pub text: String,
    pub raw_text: String,
    pub inserted_into_sandbox: bool,
    pub outcome_title: String,
    pub outcome_note: String,
    pub is_clipboard_fallback: bool,
    pub can_undo: bool,
    pub polish_pending: bool,
    pub late_polished_text: Option<String>,
    pub late_polish_label: Option<String>,
    pub history_record_id: Option<Uuid>,
    pub show_more: bool,
    pub committed_at: Instant,
}

impl CommittedToast {
    pub fn is_paste_request(&self) -> bool {
        !self.inserted_into_sandbox && !self.is_clipboard_fallback
    }
}

fn append_sandbox_text(previous: &str, text: &str) -> String {
    let separate = !previous.is_empty() && !previous.ends_with('\n') && text.contains('\n');
    if separate {
        format!("{previous}\n{text}")
    } else {
        format!("{previous}{text}")
    }
}

#[derive(Clone, Debug)]
pub enum HUDMode {
    Hidden,
    Recording {
        app_name: String,
        scene: SceneMode,
        location: EngineLocation,
    },
    Transcribing {
        engine_label: String,
        location: EngineLocation,
        is_polishing: bool,
    },
    Candidates {
        session: CandidateSession,
        active_drawer: Option<HUDDrawer>,
        committed_once: bool,
    },
    FocusMismatch(FocusMismatchPrompt),
    Committed(CommittedToast),
    Notice(LearningNotice),
    Error(HUDErrorInfo),
}

impl HUDMode {
    pub fn is_hidden(&self) -> bool {
        matches!(self, Self::Hidden)
    }

    pub fn is_editable(&self) -> bool {
        matches!(
            self,
            Self::Candidates { .. } | Self::FocusMismatch(_)
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AudioDestination {
    pub mode: ASREngineMode,
    pub endpoint: String,
    pub location: EngineLocation,
}

impl AudioDestination {
    /// Destination for audio dictated into `target_bundle_id` under the current settings.
    ///
    /// Mirrors `DictationPipeline::make_asr_client`: a private app always goes to the local engine
    /// no matter which provider is selected. Every place that decides where audio may go, or tells
    /// the user where it went, has to derive it from here.
    pub fn resolve(settings: &AppSettings, target_bundle_id: Option<&str>) -> Self {
        let mode = if target_bundle_id.is_some_and(|b| settings.is_private_app(b)) {
            ASREngineMode::LocalQwenHTTP
        } else {
            settings.asr_mode
        };
        Self {
            mode,
            endpoint: settings.cloud_config(mode).endpoint,
            location: engine_location_for(settings, mode),
        }
    }

    /// Whether audio recorded for `self` may be sent to `next`. Staying on this machine is always
    /// fine; anything that leaves it must be exactly the destination the user saw while recording.
    pub fn permits(&self, next: &Self) -> bool {
        next.location == EngineLocation::Local || self == next
    }
}

/// Speech that was recorded but not recognized. Kept until the user retries or deletes it.
#[derive(Clone, Debug)]
pub struct RecoveredAudio {
    pub path: PathBuf,
    duration_ms: i64,
    sandbox: bool,
    /// Where the user agreed to send it. Unknown for recordings from an earlier run.
    destination: Option<AudioDestination>,
    focus: Option<FocusSnapshot>,
    action: Option<DictationAction>,
}

/// An earlier dictation still being recognized after the user started the next one.
struct FinishingDictation {
    task: tokio::task::JoinHandle<()>,
    audio: RecoveredAudio,
    /// Recognized already. Only the translation or style that was asked for is outstanding.
    polishing: bool,
}

/// Puts a new formatting result into a session. What the user did to the session stays with the caller.
fn show_formatted(session: &mut CandidateSession, formatted: FormatOutput, associations: Vec<AssociationItem>) {
    session.edited_text = formatted.primary_text;
    session.primary_style = formatted.primary_style;
    session.candidates = formatted.candidates;
    session.edits = formatted.edits;
    session.diff_segments = formatted.diff_segments;
    session.applied_replacements = formatted.applied_replacements;
    session.corrections = formatted.corrections;
    session.associations = associations;
    session.selected_index = formatted.recommended_index.min(session.candidates.len().saturating_sub(1));
}

/// Wording for a dictation started with a feature shortcut. A style reads like ordinary AI polish.
fn action_text(action: DictationAction, translation: &'static str, style: &'static str) -> String {
    ui_text(if action.language().is_some() { translation } else { style })
}

fn action_failure(action: DictationAction, err: &RewriteError) -> String {
    ui_text_fmt(if action.language().is_some() { "翻译失败（{0}）" } else { "润色失败（{0}）" }, &[&err.short_label()])
}

fn polish_issue(formatted: &FormatOutput, action: Option<DictationAction>) -> String {
    formatted.edits.iter()
        .find(|e| e.kind == EditKind::LlmRewrite && !e.applied)
        .and_then(|e| e.protection_note.clone())
        .unwrap_or_else(|| ui_text(if action.and_then(DictationAction::language).is_some() { "译文为空" }
                                  else { "润色结果为空" }))
}

fn alternate_polish(formatted: &FormatOutput) -> Option<&str> {
    formatted.candidates.iter()
        .find(|c| c.style == CandidateStyle::AiPolished && ChineseFormatter::effective_char_count(&c.text) > 0)
        .map(|c| c.text.as_str())
}

fn showing_original(reason: &str) -> String {
    ui_text_fmt("{0}，这是原文", &[reason])
}

#[derive(Clone, Debug)]
pub struct LastInjection {
    pub inserted_into_sandbox: bool,
    pub previous_sandbox_text: Option<String>,
    pub committed_sandbox_text: Option<String>,
    pub raw_text: String,
    #[allow(dead_code)]
    pub final_text: String,
    pub target: Option<FocusSnapshot>,
    pub expected_after_caret: Option<CaretRange>,
    pub can_undo: bool,
    pub may_observe_replacement: bool,
    pub location: EngineLocation,
    pub history_record_id: Option<Uuid>,
}

#[derive(Clone, Debug)]
pub struct DemoSample {
    #[allow(dead_code)]
    pub id: &'static str,
    pub title: String,
    pub tag: String,
    pub scene: SceneMode,
    pub raw_text: &'static str,
}

/// Undo label of a dictionary change learned from a history revision. Kept as the key, so that the
/// history page still recognizes it after the interface language changed.
pub const HISTORY_UNDO: &str = "历史纠错";

pub fn undo_label_text(label: &str) -> String {
    if label == HISTORY_UNDO { ui_text("历史纠错") } else { label.to_owned() }
}

#[derive(Clone, Debug, PartialEq)]
pub struct LexiconEditorModal {
    pub editing_id: Option<Uuid>,
    pub frequency: i64,
    pub enabled: bool,
    pub term: String,
    pub category: LexiconCategory,
    pub aliases_text: String,
    pub note: String,
    pub pinned: bool,
}

impl LexiconEditorModal {
    pub fn new_empty() -> Self {
        Self {
            editing_id: None,
            frequency: 5,
            enabled: true,
            term: String::new(),
            category: LexiconCategory::Custom,
            aliases_text: String::new(),
            note: String::new(),
            pinned: false,
        }
    }

    pub fn from_entry(entry: &LexiconEntry) -> Self {
        Self {
            editing_id: Some(entry.id),
            frequency: entry.frequency,
            enabled: entry.enabled,
            term: entry.term.clone(),
            category: entry.category,
            aliases_text: entry.aliases.join(", "),
            note: entry.note.clone(),
            pinned: entry.pinned,
        }
    }

    pub fn to_draft_entry(&self) -> LexiconEntry {
        let aliases: Vec<String> = self
            .aliases_text
            .split([',', '，'])
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        LexiconEntry::with_options(
            self.editing_id.unwrap_or_else(Uuid::new_v4),
            &self.term,
            self.category,
            aliases,
            self.frequency,
            None,
            self.pinned,
            self.enabled,
            &self.note,
        )
    }
}

#[derive(Clone, Debug)]
pub struct LexiconImportCache {
    pub text_version: u64,
    pub file_extension: Option<String>,
    pub category: LexiconCategory,
    pub entries_len: usize,
    pub preview: ImportPreviewResult,
}

#[derive(Clone, Debug)]
pub struct LexiconImportModal {
    pub raw_text: String,
    pub text_version: u64,
    pub file_extension: Option<String>,
    pub read_error: Option<String>,
    pub category: LexiconCategory,
    pub skip_conflicts: bool,
    pub merge_existing: bool,
    pub preview_cache: Option<Arc<LexiconImportCache>>,
}

impl Default for LexiconImportModal {
    fn default() -> Self {
        Self {
            raw_text: String::new(),
            text_version: 0,
            file_extension: None,
            read_error: None,
            category: LexiconCategory::Custom,
            skip_conflicts: true,
            merge_existing: true,
            preview_cache: None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum UpdateDownloadState {
    #[default]
    Idle,
    Downloading { downloaded: u64, total: u64 },
    Verifying,
    ReadyToInstall(PathBuf),
    Installing,
    Failed(String),
}

impl UpdateDownloadState {
    pub fn is_active(&self) -> bool {
        matches!(self, Self::Downloading { .. } | Self::Verifying | Self::Installing)
    }

    pub fn is_ready(&self) -> bool {
        matches!(self, Self::ReadyToInstall(_))
    }
}

#[derive(Clone, Debug)]
pub struct LocalServiceViewStatus {
    pub running: bool,
    pub autostart_enabled: bool,
}

impl Default for LocalServiceViewStatus {
    fn default() -> Self {
        Self {
            running: false,
            autostart_enabled: false,
        }
    }
}

pub enum AppMsg {
    HealthChecked {
        request_id: Uuid,
        health: EngineHealth,
        install: LocalASRInstallation,
        service: LocalServiceViewStatus,
    },
    Transcribed {
        request_id: Uuid,
        audio_path: PathBuf,
        in_sandbox: bool,
        result: Result<(CandidateSession, bool), ASRError>,
        delete_on_success: bool,
        action: Option<DictationAction>,
    },
    TextProcessed {
        request_id: Uuid,
        session: CandidateSession,
        preview_only: bool,
    },
    SceneRebuilt {
        request_id: Uuid,
        session_id: Uuid,
        session: CandidateSession,
    },
    DirectPolishTimedOut {
        request_id: Uuid,
        session: CandidateSession,
        in_sandbox: bool,
    },
    DirectPolishFinished {
        request_id: Uuid,
        session: CandidateSession,
        in_sandbox: bool,
        result: Result<Option<RewriteResult>, RewriteError>,
    },
    CandidatePolishFinished {
        request_id: Uuid,
        session_id: Uuid,
        result: Result<Option<RewriteResult>, RewriteError>,
    },
    RewriteTested {
        request_id: Uuid,
        outcome: RewriteTestOutcome,
    },
    LocalLLMProbed {
        request_id: Uuid,
        preset_id: String,
        result: LocalLLMProbeResult,
    },
    LocalServiceToggled {
        enabled: bool,
        result: Result<(), String>,
    },
    UpdateChecked {
        manual: bool,
        result: Result<Option<ReleaseInfo>, String>,
    },
    UpdateDownloadProgress {
        id: Uuid,
        downloaded: u64,
        total: u64,
    },
    UpdateDownloadFinished {
        id: Uuid,
        installer_path: PathBuf,
        result: Result<(), String>,
    },
    /// What became of the text we typed, reported by the edit observer.
    Corrected(u64, Vec<EditResult>),
    /// The polish model has looked at these corrections. The flag is `EditResult::hasty`.
    Judged(u64, Vec<EditPair>, bool),
    DoubtsFound {
        request: u64,
        doubts: Vec<LexiconDoubt>,
    },
    Hotkey(HotkeyEvent),
    Tray(TrayEvent),
}

#[derive(Clone, Copy, Debug)]
pub struct PreviewConfig {
    pub dark: bool,
    pub language: InterfaceLanguage,
    pub palette: AppPalette,
    pub pearl: PearlColour,
    /// Height of the settings pages, to look at content below the fold.
    pub page_height: Option<f32>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EnginesPage {
    #[default]
    Speech,
    Polish,
}

/// Browsing state of "Speech & Style". It never changes which service is in use.
#[derive(Clone, Debug)]
pub struct EnginesUiState {
    pub page: EnginesPage,
    /// `None` means the service in use.
    pub viewed_asr: Option<ASREngineMode>,
    pub viewed_preset: Option<String>,
    pub model_picker_open: bool,
    pub more_open: bool,
}

impl Default for EnginesUiState {
    fn default() -> Self {
        Self {
            page: EnginesPage::default(),
            viewed_asr: None,
            viewed_preset: None,
            model_picker_open: true,
            more_open: false,
        }
    }
}

pub struct PreviewRunner {
    pub output_dir: PathBuf,
    pub screens: Vec<&'static str>,
    pub page_height: Option<f32>,
    pub current_index: usize,
    pub settle_frames: u32,
    pub screenshot_sent: bool,
    pub saved_count: usize,
    pub active_screen: &'static str,
    pub showcase_session: Option<CandidateSession>,
    pub showcase_enum_session: Option<CandidateSession>,
}

impl PreviewRunner {
    pub fn new(output_dir: PathBuf) -> Self {
        let screens = vec![
            "sandbox",
            "engines",
            "engines_sensevoice",
            "engines_paraformer",
            "engines_xasr",
            "engines_service",
            "engines_polish",
            "engines_polish_off",
            "engines_polish_more",
            "engines_counseling",
            "engines_model",
            "lexicon",
            "lexicon_learning",
            "onboarding",
            "hud_showcase",
            "panels_showcase",
            "panels_translating",
            "permissions",
            "modes",
            "theme",
            "lexicon_open",
            "history",
            "history_revision",
            "hud_shortcuts",
            "shortcuts",
            "shortcuts_added",
            "sandbox_translation",
            "learning_notice",
            "sandbox_listening",
            "recording_looks",
        ];
        Self {
            output_dir,
            screens,
            page_height: None,
            current_index: 0,
            settle_frames: 0,
            screenshot_sent: false,
            saved_count: 0,
            active_screen: "sandbox",
            showcase_session: None,
            showcase_enum_session: None,
        }
    }

    pub fn desired_size(screen: &str) -> egui::Vec2 {
        match screen {
            "hud_showcase" => egui::vec2(1190.0, 1172.0),
            "panels_showcase" | "panels_translating" => egui::vec2(960.0, 850.0),
            "hud_shortcuts" => egui::vec2(1190.0, 560.0),
            "learning_notice" => egui::vec2(520.0, 230.0),
            "recording_looks" => egui::vec2(1190.0, 640.0),
            "shortcuts_added" => egui::vec2(1180.0, 1080.0),
            "onboarding" => egui::vec2(980.0, 740.0),
            "sandbox" | "sandbox_translation" | "sandbox_listening" => crate::MAIN_WINDOW_SIZE,
            _ => egui::vec2(1180.0, 780.0),
        }
    }

    pub fn size_of(&self, screen: &str) -> egui::Vec2 {
        let size = Self::desired_size(screen);
        match (screen, self.page_height) {
            ("sandbox" | "onboarding" | "hud_showcase" | "hud_shortcuts" | "learning_notice" | "recording_looks" | "panels_showcase" | "panels_translating", _) | (_, None) => size,
            (_, Some(height)) => egui::vec2(size.x, height),
        }
    }
}

pub struct AppState {
    pub runtime: Arc<Runtime>,
    pub tx: UnboundedSender<AppMsg>,
    pub rx: UnboundedReceiver<AppMsg>,
    pub repaint_ctx: Arc<Mutex<Option<egui::Context>>>,
    pub main_hwnd_shared: Arc<AtomicIsize>,

    pub store: Arc<Mutex<LexiconStore>>,
    pub pipeline: Arc<DictationPipeline>,
    pub secret_store: Arc<dyn SecretStore>,
    pub persistent_secrets_available: bool,
    pub recorder: Arc<AudioRecorder>,
    pub hotkey_manager: Option<HotkeyManager>,
    pub hotkey_registration_failed: bool,
    pub capturing_hotkey: bool,
    pub capturing_cancel_key: bool,
    /// The feature shortcut whose key is being recorded. It may not be in the saved list yet.
    pub capturing_action: Option<DictationAction>,
    /// The translation or style asked for with a feature shortcut. None for an ordinary dictation.
    pub recording_action: Option<DictationAction>,
    armed_cancel: Option<(Uuid, CustomHotkey)>,
    pub hotkey_draft: Option<CustomHotkey>,
    pub system_tray: Option<SystemTray>,
    pub logo_texture: Option<TextureHandle>,

    // Mirror copies of store state kept in sync for lock-free UI rendering
    pub settings: AppSettings,
    pub ui_preferences: UiPreferences,
    pub project_invitation: crate::invitation::Invitation,
    pub entries: Vec<LexiconEntry>,
    pub associations: Vec<AssociationRule>,
    pub history: Vec<HistoryRecord>,
    pub learned: Vec<LearnedCorrection>,
    pub data_directory: PathBuf,
    pub temp_preview_dir: Option<PathBuf>,

    // Appearance & window chrome
    pub dark_override: Option<bool>,
    pub system_dark: bool,
    pub last_theme_poll: Instant,
    pub system_hooks_enabled: bool,
    pub selected_tab: AppTab,
    pub show_onboarding: bool,
    pub onboarding_step: usize,
    pub main_window_visible: bool,
    pub is_quitting: bool,
    pub launcher: LauncherState,
    pub is_floating_panel_visible: bool,
    pub tray_popover_open: bool,
    /// When the popover last closed because it lost focus.
    pub tray_blur_closed_at: Option<Instant>,
    pub tray_anchor: (i32, i32),

    // HUD & dictation workflow
    pub hud_mode: HUDMode,
    pub hud_position: Option<HUDPosition>,
    pub is_dragging_hud: bool,
    pub hud_drag_offset_phys: Option<(i32, i32)>,
    pub hud_last_editable: Option<bool>,
    pub hud_last_size: egui::Vec2,
    pub frame_had_popup: bool,
    pub candidate_warning: Option<(String, Instant)>,
    xasr_preview: Option<crate::xasr_preview::XasrPreview>,
    draft_interrupted: bool,
    pub locked_focus: Option<FocusSnapshot>,
    window_context: qingyu_platform::WindowContextCapture,
    pub recording_destination: Option<AudioDestination>,
    pub recording_in_sandbox: bool,
    pub recording_commit_style: Option<CommitStyle>,
    pub active_request_id: Uuid,
    pub active_task: Option<tokio::task::JoinHandle<()>>,
    pub polish_task: Option<tokio::task::JoinHandle<()>>,
    pub polish_request_id: Uuid,
    pub direct_polish_committed: bool,
    pub pending_direct_polish: Option<(CandidateSession, bool)>,
    pub last_history_record_id: Option<Uuid>,
    pub preserved_audio_path: Option<PathBuf>,
    pub preserved_audio_duration_ms: i64,
    pub preserved_audio_sandbox: bool,
    pub preserved_audio_delete_on_success: bool,
    pub preserved_audio_destination: Option<AudioDestination>,
    pub in_flight_owned_audio: HashSet<PathBuf>,
    pub recovered_audio_files: Vec<RecoveredAudio>,
    finishing: HashMap<Uuid, FinishingDictation>,
    /// Text from a private app that was never inserted: (app, text). Memory only, never on disk.
    pub unconfirmed_private_text: std::collections::VecDeque<(String, String)>,
    interruption_notice: Option<String>,
    seen_persistence_failures: u64,
    theme_preview_cache: Option<(InterfaceLanguage, CandidateSession)>,
    pub active_transcription_audio: Option<(PathBuf, i64, bool, AudioDestination)>,
    pub last_saved_draft: Option<PendingDraft>,
    pub last_draft_save_failed_at: Option<Instant>,
    pub last_injection: Option<LastInjection>,

    // Sandbox
    pub sandbox_raw_input: String,
    pub sandbox_text: String,
    pub sandbox_scene: SceneMode,
    pub sandbox_live_associations: Vec<AssociationItem>,
    pub sandbox_initialized: bool,

    // Lexicon
    pub lexicon_search: String,
    pub lexicon_focus_search: bool,
    pub lexicon_open: HashSet<LexiconFold>,
    pub lexicon_conflicts_only: bool,
    pub selected_lexicon_id: Option<Uuid>,
    pub lexicon_undo_stack: Vec<StoreSnapshot>,
    pub lexicon_editor: Option<LexiconEditorModal>,
    pub lexicon_import: Option<LexiconImportModal>,

    // Automatic learning
    pub(crate) edit_observer: Option<EditObserver>,
    pub(crate) learning_epoch: u64,
    pub(crate) judgments: Vec<tokio::task::JoinHandle<()>>,
    /// Words only the owner can decide about.
    pub doubts: Vec<LexiconDoubt>,
    pub(crate) doubts_request: u64,
    pub(crate) waiting_notice: Option<LearningNews>,
    pub(crate) lexicon_was_open: bool,

    // Associations
    pub assoc_preview_input: String,
    pub assoc_adding: bool,
    pub assoc_new_trigger: String,
    pub assoc_new_suggestion: String,
    pub assoc_new_category: String,
    pub assoc_editing_id: Option<Uuid>,

    // Modes & Privacy
    pub new_private_app_draft: String,

    // Engines & Credentials (drafts stay strictly in RAM)
    pub engines_ui: EnginesUiState,
    pub engine_primary_draft: String,
    pub engine_secondary_draft: String,
    pub engine_show_advanced: bool,
    pub engine_show_local_advanced: bool,
    pub onboarding_key_draft: String,
    pub onboarding_app_id_draft: String,
    pub secret_presence_cache: HashMap<(ASREngineMode, SecretSlot), bool>,
    pub llm_key_draft: String,
    pub rewrite_show_advanced: bool,
    pub llm_secret_presence_cache: HashMap<String, bool>,
    pub last_polish_status: Option<String>,
    pub last_polish_failed: bool,
    pub is_testing_rewrite: bool,
    pub rewrite_test_request_id: Uuid,
    pub rewrite_test_task: Option<tokio::task::JoinHandle<()>>,
    pub rewrite_test_outcome: Option<RewriteTestOutcome>,
    pub is_probing_local_llm: bool,
    pub local_llm_probe_request_id: Uuid,
    pub local_llm_probe_task: Option<tokio::task::JoinHandle<()>>,
    pub local_llm_probe_result: Option<LocalLLMProbeResult>,
    /// Asks for the main window with this page.
    pub open_main_tab: Option<AppTab>,

    // History
    pub history_draft: Option<(Uuid, String, Vec<qingyu_core::history::Correction>)>,
    pub history_query: String,
    pub history_diff_ids: std::collections::HashSet<Uuid>,
    pub history_confirm_clear: bool,
    pub copied_history_id: Option<(Uuid, Instant)>,

    // Permissions & Autostart
    pub mic_permission: MicPermissionStatus,
    pub has_input_device: bool,
    pub app_autostart_enabled: bool,

    // Health & Local setup
    pub engine_health: EngineHealth,
    pub local_install: LocalASRInstallation,
    pub local_service_status: LocalServiceViewStatus,
    pub is_checking_health: bool,
    pub changing_local_service: bool,
    pub local_service_message: Option<String>,
    pub local_prompt_copied_at: Option<Instant>,
    pub health_request_id: Uuid,
    pub last_health_poll: Instant,
    hud_recheck_for: Option<Uuid>,
    resident_recovery_attempted: bool,

    // Update check & in-app downloader
    pub checking_updates: bool,
    pub available_release: Option<ReleaseInfo>,
    pub show_update_dialog: bool,
    pub dismissed_update_tag: Option<String>,
    pub update_state: UpdateDownloadState,
    pub update_download_id: Uuid,
    pub update_download_task: Option<tokio::task::JoinHandle<()>>,
    pub update_work_dir: Option<PathBuf>,
    pub windows_install_dir: Option<PathBuf>,
    pub launching_updater: bool,

    // Floating status banner
    pub status_banner: Option<(String, bool, Instant)>,

    // Preview screenshot runner
    pub preview: Option<PreviewRunner>,
}

impl AppState {
    pub fn new(preview_dir: Option<PathBuf>, preview_cfg: Option<PreviewConfig>, dark_flag: bool) -> Self {
        let runtime = Arc::new(
            tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .worker_threads(2)
                .build()
                .expect("tokio runtime"),
        );
        let (tx, rx) = mpsc::unbounded_channel();
        let repaint_ctx: Arc<Mutex<Option<egui::Context>>> = Arc::new(Mutex::new(None));

        let is_preview = preview_dir.is_some();
        let temp_preview_dir = if is_preview {
            let p = std::env::temp_dir().join(format!("qingyu-preview-{}", Uuid::new_v4().simple()));
            let _ = std::fs::create_dir_all(&p);
            Some(p)
        } else {
            None
        };

        let mut raw_store = LexiconStore::open(temp_preview_dir.clone(), true);
        if let Some(cfg) = preview_cfg {
            raw_store.ui_preferences.interface_language = cfg.language;
            raw_store.settings.palette = cfg.palette;
            raw_store.settings.pearl = cfg.pearl;
            raw_store.settings.has_completed_onboarding = true;
            set_interface_language(cfg.language);
        } else {
            set_interface_language(raw_store.ui_preferences.interface_language);
        }

        let settings = raw_store.settings.clone();
        let ui_preferences = raw_store.ui_preferences.clone();
        let entries = raw_store.entries.clone();
        let associations = raw_store.associations.clone();
        let history = raw_store.history.clone();
        let learned = raw_store.learned.clone();
        let data_directory = raw_store.data_directory.clone();
        let show_onboarding = !is_preview && !settings.has_completed_onboarding;

        let store = Arc::new(Mutex::new(raw_store));
        let persistent_secrets_available = !is_preview && is_persistent_store_available();
        let secret_store: Arc<dyn SecretStore> = if is_preview {
            Arc::new(qingyu_core::InMemorySecretStore::new())
        } else {
            default_secret_store()
        };
        let pipeline = Arc::new(DictationPipeline::new(
            Arc::clone(&store),
            if persistent_secrets_available {
                Some(Arc::clone(&secret_store))
            } else {
                None
            },
        ));
        let recorder = Arc::new(AudioRecorder::new());

        let system_dark = if is_preview {
            preview_cfg.map_or(dark_flag, |c| c.dark)
        } else {
            system_prefers_dark()
        };
        let dark_override = if dark_flag {
            Some(true)
        } else if let Some(cfg) = preview_cfg {
            Some(cfg.dark)
        } else {
            None
        };

        let default_raw = ui_text("嗯，产品评审会定在明天上午。不对，是明天下午三点半。我会提前把 A P I 文档发到群里。");

        let mut state = Self {
            runtime,
            tx,
            rx,
            repaint_ctx,
            main_hwnd_shared: Arc::new(AtomicIsize::new(0)),
            store,
            pipeline,
            secret_store,
            persistent_secrets_available,
            recorder,
            hotkey_manager: None,
            hotkey_registration_failed: false,
            capturing_hotkey: false,
            capturing_cancel_key: false,
            capturing_action: None,
            recording_action: None,
            armed_cancel: None,
            hotkey_draft: None,
            system_tray: None,
            logo_texture: None,
            settings,
            project_invitation: Default::default(),
            ui_preferences,
            entries,
            associations,
            history,
            learned,
            data_directory,
            temp_preview_dir,
            dark_override,
            system_dark,
            last_theme_poll: Instant::now(),
            system_hooks_enabled: !is_preview,
            selected_tab: AppTab::Sandbox,
            show_onboarding,
            onboarding_step: 0,
            main_window_visible: true,
            is_quitting: false,
            launcher: LauncherState::Closed,
            is_floating_panel_visible: false,
            tray_popover_open: false,
            tray_blur_closed_at: None,
            tray_anchor: (0, 0),
            hud_mode: HUDMode::Hidden,
            hud_position: None,
            is_dragging_hud: false,
            hud_drag_offset_phys: None,
            hud_last_editable: None,
            hud_last_size: egui::vec2(522.0, 200.0),
            frame_had_popup: false,
            candidate_warning: None,
            xasr_preview: None,
            draft_interrupted: false,
            locked_focus: None,
            window_context: Default::default(),
            recording_destination: None,
            recording_in_sandbox: true,
            recording_commit_style: None,
            active_request_id: Uuid::new_v4(),
            active_task: None,
            polish_task: None,
            polish_request_id: Uuid::new_v4(),
            direct_polish_committed: false,
            pending_direct_polish: None,
            last_history_record_id: None,
            preserved_audio_path: None,
            preserved_audio_duration_ms: 0,
            preserved_audio_sandbox: true,
            preserved_audio_delete_on_success: false,
            preserved_audio_destination: None,
            in_flight_owned_audio: std::collections::HashSet::new(),
            recovered_audio_files: Vec::new(),
            finishing: HashMap::new(),
            unconfirmed_private_text: Default::default(),
            interruption_notice: None,
            seen_persistence_failures: 0,
            theme_preview_cache: None,
            active_transcription_audio: None,
            last_saved_draft: None,
            last_draft_save_failed_at: None,
            last_injection: None,
            sandbox_raw_input: default_raw,
            sandbox_text: String::new(),
            sandbox_scene: SceneMode::General,
            sandbox_live_associations: Vec::new(),
            sandbox_initialized: false,
            lexicon_search: String::new(),
            lexicon_focus_search: false,
            lexicon_open: HashSet::new(),
            lexicon_conflicts_only: false,
            selected_lexicon_id: None,
            lexicon_undo_stack: Vec::new(),
            lexicon_editor: None,
            lexicon_import: None,
            edit_observer: None,
            learning_epoch: 0,
            judgments: Vec::new(),
            doubts: Vec::new(),
            doubts_request: 0,
            waiting_notice: None,
            lexicon_was_open: false,
            assoc_preview_input: "明天下午三点半开产品评审会。".to_string(),
            assoc_adding: false,
            assoc_new_trigger: String::new(),
            assoc_new_suggestion: String::new(),
            assoc_new_category: String::new(),
            assoc_editing_id: None,
            new_private_app_draft: String::new(),
            engines_ui: EnginesUiState::default(),
            engine_primary_draft: String::new(),
            engine_secondary_draft: String::new(),
            engine_show_advanced: false,
            engine_show_local_advanced: false,
            onboarding_key_draft: String::new(),
            onboarding_app_id_draft: String::new(),
            secret_presence_cache: HashMap::new(),
            llm_key_draft: String::new(),
            rewrite_show_advanced: false,
            llm_secret_presence_cache: HashMap::new(),
            last_polish_status: None,
            last_polish_failed: false,
            is_testing_rewrite: false,
            rewrite_test_request_id: Uuid::new_v4(),
            rewrite_test_task: None,
            rewrite_test_outcome: None,
            is_probing_local_llm: false,
            local_llm_probe_request_id: Uuid::new_v4(),
            local_llm_probe_task: None,
            local_llm_probe_result: None,
            open_main_tab: None,
            history_draft: None,
            history_query: String::new(),
            history_diff_ids: std::collections::HashSet::new(),
            history_confirm_clear: false,
            copied_history_id: None,
            mic_permission: MicPermissionStatus::Unknown,
            has_input_device: true,
            app_autostart_enabled: false,
            engine_health: EngineHealth::unknown(),
            local_install: LocalASRInstallation::default(),
            local_service_status: LocalServiceViewStatus::default(),
            is_checking_health: false,
            changing_local_service: false,
            local_service_message: None,
            local_prompt_copied_at: None,
            health_request_id: Uuid::new_v4(),
            last_health_poll: Instant::now().checked_sub(Duration::from_secs(60)).unwrap_or_else(Instant::now),
            hud_recheck_for: None,
            resident_recovery_attempted: false,
            checking_updates: false,
            available_release: None,
            show_update_dialog: false,
            dismissed_update_tag: None,
            update_state: UpdateDownloadState::Idle,
            update_download_id: Uuid::nil(),
            update_download_task: None,
            update_work_dir: None,
            windows_install_dir: detect_windows_install_dir(),
            launching_updater: false,
            status_banner: None,
            preview: preview_dir.map(|dir| {
                let mut runner = PreviewRunner::new(dir);
                runner.page_height = preview_cfg.and_then(|cfg| cfg.page_height);
                runner
            }),
        };

        if is_preview {
            state.seed_preview_showcase();
        } else {
            AudioRecorder::sweep_stale_temp_files();
            state.recovered_audio_files = AudioRecorder::list_recovered_files()
                .into_iter()
                .map(|path| RecoveredAudio {
                    duration_ms: AudioRecorder::duration_ms(&path),
                    path,
                    sandbox: true,
                    destination: None,
                    focus: None,
                    action: None,
                })
                .collect();
            state.recover_pending_draft();
            state.refresh_permissions();
            state.refresh_all_llm_secret_presence();
            state.init_system_hooks();
            state.refresh_engine_health();
            state.restore_cached_release();
            state.maybe_auto_check_updates();
        }

        state
    }

    pub fn attach_context(&mut self, ctx: &egui::Context, logo: Option<TextureHandle>) {
        if let Ok(mut guard) = self.repaint_ctx.lock() {
            *guard = Some(ctx.clone());
        }
        self.logo_texture = logo;
    }

    pub fn set_main_hwnd(&self, hwnd: NativeWindowId) {
        self.main_hwnd_shared.store(hwnd, Ordering::SeqCst);
    }

    fn init_system_hooks(&mut self) {
        // Hotkey manager
        let tx_hk = self.tx.clone();
        let ctx_hk = Arc::clone(&self.repaint_ctx);
        let hwnd_hk = Arc::clone(&self.main_hwnd_shared);
        match HotkeyManager::start(self.settings.hotkey_preset, false, move |ev| {
            let _ = tx_hk.send(AppMsg::Hotkey(ev));
            if let Ok(g) = ctx_hk.lock() {
                if let Some(c) = g.as_ref() {
                    c.request_repaint();
                }
            }
            wake_window_paint(hwnd_hk.load(Ordering::SeqCst));
        }) {
            Ok(mgr) => {
                mgr.configure(self.settings.hotkey_preset, self.settings.active_hotkey(),
                              self.settings.active_dictation_shortcuts(), 0);
                self.hotkey_registration_failed = !mgr.is_active();
                self.hotkey_manager = Some(mgr);
            }
            Err(_) => {
                self.hotkey_registration_failed = true;
            }
        }

        // System tray
        let tx_tr = self.tx.clone();
        let ctx_tr = Arc::clone(&self.repaint_ctx);
        let hwnd_tr = Arc::clone(&self.main_hwnd_shared);
        let tooltip = ui_text("清语输入法");
        if let Ok(tray) = SystemTray::start(crate::fonts::TRAY_ICON_PNG, &tooltip, move |ev| {
            let _ = tx_tr.send(AppMsg::Tray(ev));
            let hwnd = hwnd_tr.load(Ordering::SeqCst);
            if matches!(ev, TrayEvent::OpenMainWindow) {
                request_show_main_window(hwnd);
            } else {
                wake_window_paint(hwnd);
            }
            if let Ok(g) = ctx_tr.lock() {
                if let Some(c) = g.as_ref() {
                    c.request_repaint();
                }
            }
        }) {
            tray.update_labels(
                &ui_text("打开主窗口"),
                &ui_text("开始听写"),
                &ui_text("桌面浮标"),
                &ui_text("退出"),
            );
            self.system_tray = Some(tray);
        }
        self.start_edit_observer();
    }

    pub fn is_dark(&self) -> bool {
        self.dark_override.unwrap_or(match self.settings.appearance_mode {
            AppearanceMode::System => self.system_dark,
            AppearanceMode::Light => false,
            AppearanceMode::Dark => true,
        })
    }

    pub fn theme_preview_session(&mut self) -> &CandidateSession {
        let lang = self.ui_preferences.interface_language.resolved();
        let needs_build = self
            .theme_preview_cache
            .as_ref()
            .is_none_or(|(cached, _)| *cached != lang);
        if needs_build {
            let raw = ui_text("嗯，产品评审会定在明天上午。不对，是明天下午三点半。我会提前把 A P I 文档发到群里。");
            let session = self.build_showcase_session(&raw, SceneMode::General, &ui_text("微信"), 637);
            self.theme_preview_cache = Some((lang, session));
        }
        &self.theme_preview_cache.as_ref().expect("theme preview cache").1
    }

    pub fn theme(&self) -> Theme {
        Theme {
            recording_look: self.settings.recording_look,
            ..Theme::new(self.settings.palette, self.settings.pearl, self.is_dark())
        }
    }

    pub fn current_engine_location(&self) -> EngineLocation {
        engine_location_for(&self.settings, self.settings.asr_mode)
    }

    /// Where audio for the app locked at recording start would go right now.
    fn current_audio_destination(&self, in_sandbox: bool) -> AudioDestination {
        let target = if in_sandbox { None } else { self.locked_focus.as_ref() };
        AudioDestination::resolve(&self.settings, target.map(|f| f.target.bundle_id.as_str()))
    }

    /// Closes the tray popover and forgets the window captured when it was opened.
    pub fn close_tray_popover(&mut self) {
        self.tray_popover_open = false;
        clear_tray_captured_window();
    }

    pub fn uses_sense_voice(&self) -> bool {
        if self.engine_health.is_healthy && self.engine_health.location == EngineLocation::Local
            && self.engine_health.local_state.is_some()
        {
            return self.engine_health.is_sense_voice;
        }
        LocalQwenASRClient::is_sense_voice_address(&self.settings.local_qwen_url)
    }

    pub fn uses_xasr(&self) -> bool {
        LocalQwenASRClient::is_xasr_address(&self.settings.local_qwen_url)
            || (self.engine_health.is_healthy && self.engine_health.location == EngineLocation::Local
                && self.engine_health.is_xasr)
    }

    pub fn uses_paraformer(&self) -> bool {
        LocalQwenASRClient::is_paraformer_address(&self.settings.local_qwen_url)
            || (self.engine_health.is_healthy && self.engine_health.location == EngineLocation::Local
                && self.engine_health.is_paraformer)
    }

    /// Product name of the local model behind `mode`. `None` for Qwen3-ASR and cloud services.
    pub fn local_asr_label(&self, mode: ASREngineMode) -> Option<&'static str> {
        if mode != ASREngineMode::LocalQwenHTTP {
            None
        } else if self.uses_xasr() {
            Some("X-ASR")
        } else if self.uses_paraformer() {
            Some("Paraformer")
        } else if self.uses_sense_voice() {
            Some("SenseVoice")
        } else {
            None
        }
    }

    pub fn can_preview_xasr(&self) -> bool {
        self.settings.asr_mode == ASREngineMode::LocalQwenHTTP && self.uses_xasr()
    }

    pub fn current_asr_title(&self) -> String {
        let mode = self.settings.asr_mode;
        self.local_asr_label(mode).map_or_else(|| mode.short_title(), str::to_owned)
    }

    pub fn engine_status_line(&self) -> String {
        if self.recorder.is_recording() {
            format!("{}{}", self.current_asr_title(), ui_text(" · 正在听写"))
        } else if let HUDMode::Transcribing { is_polishing, ref engine_label, .. } = self.hud_mode {
            if is_polishing {
                format!(
                    "{}{}",
                    self.settings.active_rewrite_preset().localized_short_title(),
                    ui_text(" · 正在润色")
                )
            } else {
                format!("{}{}", engine_label, ui_text(" · 正在识别"))
            }
        } else {
            format!("{} · {}", self.current_asr_title(), self.engine_health.title)
        }
    }

    pub fn desktop_hud_should_show(&self) -> bool {
        if self.preview.is_some() {
            return false;
        }
        self.shows_live_hud() || self.launcher != LauncherState::Closed
    }

    pub fn shows_live_hud(&self) -> bool {
        self.is_floating_panel_visible && !self.hud_mode.is_hidden() && !self.is_quietly_done()
    }

    /// The text is in place and there is nothing to choose, so nobody needs to be told.
    pub fn is_quietly_done(&self) -> bool {
        matches!(&self.hud_mode, HUDMode::Committed(toast)
            if !self.settings.show_paste_notice && toast.is_paste_request() && toast.late_polished_text.is_none())
    }

    pub fn demo_samples() -> Vec<DemoSample> {
        vec![
            DemoSample {
                id: "mixed",
                title: ui_text("中英混输 + 改口"),
                tag: ui_text("高风险不静默"),
                scene: SceneMode::General,
                raw_text: "嗯，那个，我们今天把电脑上的 Typeless 替代原型跑通。不对，是先用 Quin三 A S R 测一下延迟，然后再接 A P I 做口语润色，顺便支持一下 Git Hub。",
            },
            DemoSample {
                id: "homophone",
                title: ui_text("分点 + 同音词"),
                tag: ui_text("逐项撤销"),
                scene: SceneMode::Notes,
                raw_text: "第一，按住快捷键就能开始说话。第二，日常沟通里经常会夹杂很多“嗯啊”之类的口水话，还需要一层清亮的上下文润色。第三，涉及私人备忘录时，完全在本地完成识别更安心。",
            },
            DemoSample {
                id: "protected",
                title: ui_text("人名/数字/否定保护"),
                tag: ui_text("安全边界"),
                scene: SceneMode::General,
                raw_text: "明天不要发给李明，等张总确认 3.14 版本和 ¥1200 预算后，再把 https://example.com:8412 贴过去。明天两点开会，不对，是三点。",
            },
            DemoSample {
                id: "meeting",
                title: ui_text("会议短句 + 联想"),
                tag: ui_text("聊天模式"),
                scene: SceneMode::Chat,
                raw_text: "明天下午三点半开产品评审会。",
            },
        ]
    }

    pub fn build_showcase_session(&self, raw: &str, scene: SceneMode, app_name: &str, latency_ms: i64) -> CandidateSession {
        let out = ChineseFormatter::format(raw, scene, &self.settings, &self.entries, None);
        let assoc = ChineseFormatter::predict_associations(
            &out.primary_text,
            &self.associations,
            &self.entries,
            &[],
            4,
        );
        let recommended = out.recommended_index.min(out.candidates.len().saturating_sub(1));
        CandidateSession {
            spelling_context: Default::default(),
            id: Uuid::new_v4(),
            raw_text: raw.to_string(),
            edited_text: out.primary_text,
            primary_style: out.primary_style,
            has_manual_edits: false,
            audio_duration_ms: 3200,
            asr_latency_ms: latency_ms,
            polish_latency_ms: 4,
            scene,
            active_app_name: app_name.to_string(),
            active_bundle_id: "wechat.exe".to_string(),
            target: Some(FocusTarget::new(100, "wechat.exe", app_name)),
            is_private_app: false,
            candidates: out.candidates,
            edits: out.edits,
            diff_segments: out.diff_segments,
            applied_replacements: out.applied_replacements,
            corrections: out.corrections,
            associations: assoc,
            selected_index: recommended,
            asr_engine_label: ui_text("本机 Qwen3-ASR 0.6B"),
            engine_location: EngineLocation::Local,
            rewrite_engine_label: ui_text("本地安全规则"),
            llm_latency_ms: None,
            is_polishing: false,
            polish_rejected: false,
            cached_llm_polish: None,
            llm_status_note: None,
            action: None,
            created_at: Utc::now(),
        }
    }

    pub fn seed_preview_showcase(&mut self) {
        let raw = ui_text("嗯，产品评审会定在明天上午。不对，是明天下午三点半。我会提前把 A P I 文档发到群里。");
        let session = self.build_showcase_session(&raw, SceneMode::General, &ui_text("微信"), 637);
        let raw_enum = ui_text("第一，按住快捷键就能开始说话。第二，日常沟通还需要一层清亮的上下文润色。第三，本地完成识别更安心。");
        let enum_session = self.build_showcase_session(&raw_enum, SceneMode::Notes, &ui_text("记事本"), 1120);

        self.sandbox_raw_input = raw;
        self.sandbox_text = session.edited_text.clone();
        self.update_sandbox_live_associations();
        self.sandbox_initialized = true;
        self.hud_mode = HUDMode::Candidates {
            session: session.clone(),
            active_drawer: None,
            committed_once: false,
        };
        self.engine_health = EngineHealth::new(
            true,
            EngineLocation::Local,
            ui_text("本机已就绪"),
            "Qwen3-ASR-0.6B · 127.0.0.1:8412",
            Some(2),
            Some(qingyu_core::LocalServiceState::Shared),
        );
        self.mic_permission = MicPermissionStatus::Granted;
        self.has_input_device = true;

        self.history = [
            ui_text("明天下午三点半开产品评审会。"),
            ui_text("记得带上相机和备用电池。"),
            ui_text("周末一起去海边看日出吧。"),
        ]
        .into_iter()
        .map(|text| HistoryRecord {
            revised_text: None,
            id: Uuid::new_v4(),
            timestamp: Utc::now(),
            active_app_name: ui_text("记事本"),
            scene: SceneMode::Notes,
            raw_text: text.clone(),
            final_text: text,
            selected_style: session.primary_style,
            asr_engine_label: ui_text("本机千问"),
            engine_location: EngineLocation::Local,
            asr_latency_ms: 637,
            applied_replacements: Vec::new(),
            applied_edits: Vec::new(),
        })
        .collect();

        self.lexicon_undo_stack.push(StoreSnapshot::Entries {
            label: ui_text("示例撤销"),
            learned: self.learned.clone(),
            after: Some((self.entries.clone(), self.learned.clone())),
            entries: self.entries.clone(),
        });

        if let Some(ref mut pr) = self.preview {
            pr.showcase_session = Some(session);
            pr.showcase_enum_session = Some(enum_session);
        }
    }

    pub fn prepare_preview_screen(&mut self, screen: &str) {
        self.show_onboarding = false;
        self.lexicon_editor = None;
        self.lexicon_import = None;
        self.show_update_dialog = false;
        self.launcher = LauncherState::Closed;
        self.engine_show_local_advanced = false;
        self.settings.local_qwen_url = LocalQwenASRClient::SHARED_ADDRESS.to_owned();
        match screen {
            "sandbox" | "sandbox_translation" | "sandbox_listening" => {
                self.selected_tab = AppTab::Sandbox;
                if screen == "sandbox_translation" {
                    self.settings.dictation_shortcuts = AppSettings::default().dictation_shortcuts;
                    let action = DictationAction::Translate(qingyu_core::TranslationLanguage::English);
                    self.settings.set_hotkey_for(action, Some(CustomHotkey { key: 163, modifiers: 0, hold: true }));
                }
                self.settings.asr_mode = ASREngineMode::LocalQwenHTTP;
                self.settings.commit_style = CommitStyle::CandidateBar;
                if screen == "sandbox_listening" {
                    self.hud_mode = HUDMode::Recording { app_name: ui_text("试写与浮窗"), scene: SceneMode::General, location: EngineLocation::Local };
                }
                self.engine_health = EngineHealth::new(
                    true,
                    EngineLocation::Local,
                    ui_text("本机已就绪"),
                    "Qwen3-ASR-0.6B · 127.0.0.1:8412",
                    Some(2),
                    Some(qingyu_core::LocalServiceState::Shared),
                );
            }
            "engines_polish" | "engines_polish_off" | "engines_polish_more" | "engines_counseling" | "engines_model" => {
                self.selected_tab = AppTab::Engines;
                self.settings.asr_mode = ASREngineMode::LocalQwenHTTP;
                self.settings.ai_polish_enabled = screen != "engines_polish_off";
                self.settings.rewrite_preset_id = "deepseek".to_string();
                self.llm_secret_presence_cache.insert("deepseek".to_string(), true);
                self.engine_health = EngineHealth::new(
                    true,
                    EngineLocation::Local,
                    ui_text("本机已就绪"),
                    "Qwen3-ASR-0.6B · 127.0.0.1:8412",
                    Some(2),
                    Some(qingyu_core::LocalServiceState::Shared),
                );
                let more = screen == "engines_polish_more";
                let counseling = screen == "engines_counseling";
                self.settings.rewrite_tone_style = if counseling {
                    qingyu_core::RewriteToneStyle::Counseling
                } else {
                    qingyu_core::RewriteToneStyle::None
                };
                self.engines_ui = EnginesUiState {
                    page: EnginesPage::Polish,
                    viewed_preset: (screen == "engines_model").then(|| "googleGemini".to_string()),
                    model_picker_open: !more && !counseling,
                    more_open: more,
                    ..Default::default()
                };
            }
            "engines_sensevoice" | "engines_service" | "engines_paraformer" | "engines_xasr" => {
                self.selected_tab = AppTab::Engines;
                self.engines_ui = EnginesUiState::default();
                self.settings.asr_mode = ASREngineMode::LocalQwenHTTP;
                let streaming = screen == "engines_xasr";
                let small = screen == "engines_paraformer";
                let (address, detail) = if streaming {
                    (LocalQwenASRClient::XASR_ADDRESS, "X-ASR-zh-en-480ms-int8 · 127.0.0.1:18414")
                } else if small {
                    (LocalQwenASRClient::PARAFORMER_ADDRESS, "Paraformer-zh-small-int8 · 127.0.0.1:18415")
                } else {
                    (LocalQwenASRClient::SENSE_VOICE_ADDRESS, "SenseVoiceSmall-int8 · 127.0.0.1:18413")
                };
                self.settings.local_qwen_url = address.to_owned();
                self.settings.ai_polish_enabled = !small;
                self.engine_show_local_advanced = screen == "engines_service";
                self.engine_health = EngineHealth::new(
                    true, EngineLocation::Local, ui_text("本机已就绪"),
                    detail,
                    Some(2), Some(qingyu_core::LocalServiceState::Shared),
                );
                self.engine_health.is_sense_voice = !streaming && !small;
                self.engine_health.is_paraformer = small;
                self.engine_health.is_xasr = streaming;
                self.engine_health.supports_xasr_preview = streaming;
            }
            "engines" => {
                self.selected_tab = AppTab::Engines;
                self.settings.asr_mode = ASREngineMode::AliyunQwen;
                self.engine_health = EngineHealth::new(
                    false,
                    EngineLocation::Cloud,
                    ui_text("外发已锁定"),
                    ui_text("请开启「允许向阿里千问上传音频」"),
                    None,
                    None,
                );
            }
            "learning_notice" => {}
            "lexicon" | "lexicon_learning" => {
                self.settings.ai_polish_enabled = false;
                self.selected_tab = AppTab::Lexicon;
                if screen == "lexicon_learning" {
                    self.seed_learning_preview();
                }
                self.settings.asr_mode = ASREngineMode::LocalQwenHTTP;
                self.engine_health = EngineHealth::new(
                    true,
                    EngineLocation::Local,
                    ui_text("本机已就绪"),
                    "Qwen3-ASR-0.6B · 127.0.0.1:8412",
                    Some(2),
                    Some(qingyu_core::LocalServiceState::Shared),
                );
            }
            "onboarding" => {
                self.selected_tab = AppTab::Sandbox;
                self.settings.asr_mode = ASREngineMode::LocalQwenHTTP;
                self.onboarding_step = 0;
                self.show_onboarding = true;
                self.local_install = LocalASRInstallation::default();
                self.local_service_status = LocalServiceViewStatus::default();
                self.engine_health = EngineHealth::new(
                    false,
                    EngineLocation::Local,
                    ui_text("服务未启动"),
                    ui_text("未连接到 127.0.0.1:8412"),
                    None,
                    Some(qingyu_core::LocalServiceState::Offline),
                );
            }
            "panels_showcase" | "panels_translating" | "hud_showcase" => {
                let translating = screen == "panels_translating";
                self.settings.dictation_translation = translating.then_some(qingyu_core::TranslationLanguage::English);
                self.settings.ai_polish_enabled = translating;
                self.settings.rewrite_tone_style = if translating { qingyu_core::RewriteToneStyle::Warm } else { qingyu_core::RewriteToneStyle::None };
                self.settings.asr_mode = ASREngineMode::LocalQwenHTTP;
                self.settings.commit_style = CommitStyle::DirectWithUndo;
                self.launcher = LauncherState::Compact;
                self.engine_health = EngineHealth::new(
                    true,
                    EngineLocation::Local,
                    ui_text("本机已就绪"),
                    "Qwen3-ASR-0.6B · 127.0.0.1:8412",
                    Some(2),
                    Some(qingyu_core::LocalServiceState::Shared),
                );
            }
            "permissions" | "shortcuts" | "shortcuts_added" => {
                self.settings.dictation_shortcuts = AppSettings::default().dictation_shortcuts;
                self.selected_tab = if screen == "permissions" { AppTab::Permissions } else { AppTab::Shortcuts };
                if screen == "shortcuts_added" {
                    use qingyu_core::{RewriteToneStyle::{Strict, Warm}, TranslationLanguage::{English, Japanese}};
                    for (i, action) in [DictationAction::Translate(English), DictationAction::Style(Warm),
                                        DictationAction::Translate(Japanese), DictationAction::Style(Strict)].into_iter().enumerate() {
                        self.settings.set_hotkey_for(action, Some(CustomHotkey { key: 49 + i as u16, modifiers: 2, hold: i == 1 }));
                    }
                    let key = |key, modifiers, hold| Some(CustomHotkey { key, modifiers, hold });
                    self.settings.set_hotkey_for(DictationAction::TranslateInStyle(English, Warm), key(163, 0, true));
                    self.settings.set_hotkey_for(DictationAction::TranslateInStyle(Japanese, Strict), key(53, 2, false));
                }
                self.settings.asr_mode = ASREngineMode::LocalQwenHTTP;
                self.engine_health = EngineHealth::new(
                    true,
                    EngineLocation::Local,
                    ui_text("本机已就绪"),
                    "Qwen3-ASR-0.6B · 127.0.0.1:8412",
                    Some(2),
                    Some(qingyu_core::LocalServiceState::Shared),
                );
            }
            "modes" => self.selected_tab = AppTab::Modes,
            "theme" => self.selected_tab = AppTab::Theme,
            "lexicon_open" => {
                self.selected_tab = AppTab::Lexicon;
                self.selected_lexicon_id = self.entries.iter().find(|e| e.term == "GitHub").map(|e| e.id);
                self.lexicon_open.extend([LexiconFold::Words(LexiconCategory::Tech), LexiconFold::Rules]);
            }
            "history" => self.selected_tab = AppTab::History,
            "history_revision" => {
                self.selected_tab = AppTab::History;
                if let Some(item) = self.history.first_mut() {
                    item.raw_text = "请用 AGY 做时机测试。".into();
                    item.final_text = "请用 HY 做时机测试。".into();
                    self.history_draft = Some((item.id, "请用 AGY 做实机测试。".into(), Vec::new()));
                }
            }
            _ => {}
        }
    }

    // MARK: - Persistence

    pub fn sync_from_store(&mut self) {
        if let Ok(guard) = self.store.lock() {
            if let Some(edit) = self.lexicon_undo_stack.last_mut() {
                edit.finish(&guard);
            }
            self.settings = guard.settings.clone();
            self.ui_preferences = guard.ui_preferences.clone();
            self.entries = guard.entries.clone();
            self.associations = guard.associations.clone();
            self.history = guard.history.clone();
            self.learned = guard.learned.clone();
        }
    }

    pub fn persist_settings(&mut self) {
        let reset_learning = self.store.lock().is_ok_and(|s|
            s.settings.learn_from_edits != self.settings.learn_from_edits
                || s.settings.private_app_bundle_ids != self.settings.private_app_bundle_ids);
        if reset_learning || !self.settings.use_window_context || !self.settings.fix_sound_alikes {
            self.window_context.cancel();
        }
        if reset_learning {
            self.discard_edit_tracking();
            if self.system_hooks_enabled && self.settings.learn_from_edits { self.start_edit_observer(); }
        }
        if self.xasr_preview.is_some() && (!self.can_preview_xasr() || !self.settings.xasr_inline_preview
            || self.settings.commit_style != CommitStyle::DirectWithUndo
            || self.recording_destination.as_ref().is_some_and(|d| !d.permits(&self.current_audio_destination(self.recording_in_sandbox)))) {
            self.end_xasr_preview();
        }
        if let Ok(mut guard) = self.store.lock() {
            if guard.settings.local_qwen_url != self.settings.local_qwen_url
                || guard.settings.asr_mode != self.settings.asr_mode
            {
                self.health_request_id = Uuid::new_v4();
                if self.hud_recheck_for.take() == Some(self.active_request_id) {
                    if let HUDMode::Error(info) = &mut self.hud_mode {
                        info.title = ui_text("引擎已切换");
                        info.message.clear();
                    }
                }
                self.is_checking_health = false;
                self.local_service_message = None;
                self.local_prompt_copied_at = None;
                self.engine_health = EngineHealth::unknown();
            }
            guard.settings = self.settings.clone();
            if self.preview.is_none() {
                guard.save_settings();
            }
        }
    }

    pub fn persist_ui_preferences(&mut self) {
        if let Ok(mut guard) = self.store.lock() {
            guard.ui_preferences = self.ui_preferences.clone();
            if self.preview.is_none() {
                guard.save_ui_preferences();
            }
        }
    }

    pub fn select_language(&mut self, lang: InterfaceLanguage) {
        self.ui_preferences.interface_language = lang;
        set_interface_language(lang);
        self.persist_ui_preferences();
        if let Some(ref tray) = self.system_tray {
            tray.update_tooltip(&ui_text("清语输入法"));
            tray.update_labels(
                &ui_text("打开主窗口"),
                &ui_text(if self.recorder.is_recording() { "结束听写" } else { "开始听写" }),
                &ui_text("桌面浮标"),
                &ui_text("退出"),
            );
        }
        self.refresh_engine_health();
    }

    pub fn complete_onboarding(&mut self) {
        self.show_onboarding = false;
        self.settings.has_completed_onboarding = true;
        self.onboarding_key_draft.clear();
        self.onboarding_app_id_draft.clear();
        self.persist_settings();
    }

    pub fn show_banner(&mut self, text: impl Into<String>, show_undo: bool) {
        self.status_banner = Some((text.into(), show_undo, Instant::now()));
    }

    pub fn clear_engine_drafts(&mut self) {
        self.engine_primary_draft.clear();
        self.engine_secondary_draft.clear();
        self.onboarding_key_draft.clear();
        self.onboarding_app_id_draft.clear();
    }

    // MARK: - Periodic Tick & Message Drain

    pub fn tick(&mut self, ctx: &egui::Context) {
        self.drain_messages(ctx);
        if self.xasr_preview.is_some() {
            match self.hud_mode {
                HUDMode::Recording { .. } => {
                    if let Some(live) = &mut self.xasr_preview {
                        live.refresh(&mut self.sandbox_raw_input);
                    }
                }
                HUDMode::Transcribing { .. } => {}
                _ => self.end_xasr_preview(),
            }
        }
        self.sync_cancel_key();
        if self.recorder.is_interrupted() {
            self.interrupt_recording(ui_text("麦克风已断开或录音中断，只识别了中断前的内容。"));
        }
        self.report_persistence_failure();

        let now = Instant::now();

        // Auto-dismiss status banner after 3.6s
        if let Some((_, _, at)) = self.status_banner {
            if now.duration_since(at) >= Duration::from_millis(3600) {
                self.status_banner = None;
            }
        }

        // Auto-dismiss candidate warning after 3.2s
        if let Some((_, at)) = self.candidate_warning {
            if now.duration_since(at) >= Duration::from_millis(3200) {
                self.candidate_warning = None;
            }
        }

        // Clear 1.5s green check on copied history item
        if let Some((_, at)) = self.copied_history_id {
            if now.duration_since(at) >= Duration::from_millis(1500) {
                self.copied_history_id = None;
            }
        }

        // Clear 2s copied prompt indicator
        if let Some(at) = self.local_prompt_copied_at {
            if now.duration_since(at) >= Duration::from_secs(2) {
                self.local_prompt_copied_at = None;
            }
        }

        // Auto-dismiss committed toast unless dragging HUD (extended while late AI polish is pending).
        let mut toast_expired = false;
        if let HUDMode::Committed(ref mut toast) = self.hud_mode {
            if self.is_dragging_hud {
                toast.committed_at = now;
            } else {
                let ttl = if toast.polish_pending {
                    Duration::from_secs(13)
                } else if toast.late_polished_text.is_some() {
                    Duration::from_secs(6)
                } else {
                    Duration::from_secs(4)
                };
                if now.duration_since(toast.committed_at) >= ttl {
                    toast_expired = true;
                }
            }
        }
        if toast_expired {
            self.abort_polish_task();
            self.hud_mode = HUDMode::Hidden;
            self.is_floating_panel_visible = false;
        }

        self.tick_learning(now);

        // Poll system theme every 2s when following system
        if self.system_hooks_enabled && self.dark_override.is_none() && now.duration_since(self.last_theme_poll) >= Duration::from_secs(2) {
            self.last_theme_poll = now;
            self.system_dark = system_prefers_dark();
        }

        // A tray-only app may receive no UI events for hours. Schedule the next check
        // explicitly, and watch only the opted-in QingYu service in the background.
        let watching = self.show_onboarding
            || (self.main_window_visible && self.selected_tab == AppTab::Engines)
            || self.showing_local_recheck();
        if self.system_hooks_enabled
            && self.settings.asr_mode == ASREngineMode::LocalQwenHTTP
            && (watching || self.manages_local_resident())
            && !self.is_checking_health
            && !self.changing_local_service
        {
            let interval = Duration::from_secs(if watching && !self.engine_health.is_healthy { 3 } else { 15 });
            let remaining = interval.saturating_sub(now.duration_since(self.last_health_poll));
            if remaining.is_zero() {
                self.check_engine_health_in_background(!watching);
            } else {
                ctx.request_repaint_after(remaining);
            }
        }

        // Ensure smooth animation while recording/transcribing/toasting
        match self.hud_mode {
            HUDMode::Recording { .. } => ctx.request_repaint_after(Duration::from_millis(33)),
            HUDMode::Transcribing { .. } => ctx.request_repaint_after(Duration::from_millis(80)),
            HUDMode::Committed(_) | HUDMode::Notice(_) => ctx.request_repaint_after(Duration::from_millis(250)),
            _ => {
                if self.status_banner.is_some() || self.copied_history_id.is_some() {
                    ctx.request_repaint_after(Duration::from_millis(250));
                }
            }
        }
    }

    /// Every failed save goes through here, so no screen can claim "saved" while the disk refused.
    fn report_persistence_failure(&mut self) {
        let failed = match self.store.try_lock() {
            Ok(store) if store.persistence_failures != self.seen_persistence_failures => {
                self.seen_persistence_failures = store.persistence_failures;
                store.last_persistence_error.clone()
            }
            _ => None,
        };
        if let Some(message) = failed {
            self.show_banner(message, false);
        }
    }

    fn drain_messages(&mut self, ctx: &egui::Context) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                AppMsg::HealthChecked {
                    request_id,
                    health,
                    install,
                    service,
                } => {
                    if request_id == self.health_request_id {
                        self.engine_health = health;
                        self.local_install = install;
                        self.local_service_status = service;
                        self.pipeline
                            .set_local_agent_enabled(self.local_service_status.running || self.local_service_status.autostart_enabled);
                        self.is_checking_health = false;
                        self.last_health_poll = Instant::now();
                        if !self.changing_local_service && self.manages_local_resident() && self.engine_health.is_healthy {
                            self.resident_recovery_attempted = false;
                        }
                        if self.system_hooks_enabled && self.should_recover_resident() {
                            self.start_local_resident(false);
                        }
                        self.update_local_recheck();
                    }
                }
                AppMsg::Transcribed {
                    request_id,
                    audio_path,
                    in_sandbox,
                    result,
                    delete_on_success,
                    action,
                } => {
                    if delete_on_success {
                        self.in_flight_owned_audio.remove(&audio_path);
                    }
                    if let Some(earlier) = self.finishing.remove(&request_id) {
                        match result {
                            // It goes to history. Save what was asked for.
                            Ok((session, false)) if !earlier.polishing && session.action.is_some()
                                && self.pipeline.should_run_action(&session.raw_text, &session.active_bundle_id) =>
                            {
                                self.run_action_in_background(request_id, earlier.audio, session);
                            }
                            result => self.finish_in_background(earlier.audio, result),
                        }
                        continue;
                    }
                    if request_id != self.active_request_id {
                        if delete_on_success
                            && self.preserved_audio_path.as_ref() != Some(&audio_path)
                            && self
                                .active_transcription_audio
                                .as_ref()
                                .is_none_or(|(p, _, _, _)| p != &audio_path)
                        {
                            AudioRecorder::cleanup_file(&audio_path);
                        }
                        continue;
                    }
                    self.active_transcription_audio = None;
                    match result {
                        Ok((session, asr_changed)) => {
                            if delete_on_success {
                                AudioRecorder::cleanup_file(&audio_path);
                            }
                            self.preserved_audio_path = None;
                            self.preserved_audio_delete_on_success = false;
                            self.preserved_audio_destination = None;
                            self.handle_transcription_session(session, in_sandbox, false, !asr_changed);
                        }
                        Err(err) => {
                            let loc = match self.hud_mode {
                                HUDMode::Transcribing { location, .. } => location,
                                _ => self.current_engine_location(),
                            };
                            self.recording_action = action;
                            let is_empty = matches!(err, ASRError::EmptyTranscript);
                            // A long empty transcript may indicate an engine failure, not silence.
                            let discard = is_empty && self.preserved_audio_duration_ms < 10_000;
                            let can_retry = !discard && (delete_on_success || audio_path.is_file());
                            if discard {
                                if delete_on_success {
                                    AudioRecorder::cleanup_file(&audio_path);
                                }
                                self.preserved_audio_path = None;
                                self.preserved_audio_delete_on_success = false;
                            } else if can_retry {
                                // Preserve both temporary recordings and user-imported audio files
                                // for retry, tracking ownership so imported files are never deleted.
                                self.preserved_audio_path = Some(audio_path);
                                self.preserved_audio_sandbox = in_sandbox;
                                self.preserved_audio_delete_on_success = delete_on_success;
                            }
                            let (kind, title, can_recheck) = match err {
                                ASRError::Timeout(_) => (HUDErrorKind::Timeout, ui_text("识别超时"), true),
                                ASRError::EmptyTranscript => (HUDErrorKind::EmptyTranscript, ui_text("未检测到语音"), false),
                                ASRError::ExternalUploadDisabled => (HUDErrorKind::EngineUnavailable, ui_text("外发已锁定"), true),
                                ASRError::MissingAPIKey { .. } | ASRError::MissingAPIKeyEnv(_) => {
                                    (HUDErrorKind::EngineUnavailable, ui_text("缺少 API Key"), true)
                                }
                                _ => (HUDErrorKind::EngineUnavailable, ui_text("识别服务不可用"), true),
                            };
                            self.hud_mode = HUDMode::Error(HUDErrorInfo {
                                kind,
                                title,
                                message: err.to_string(),
                                location: loc,
                                can_retry_audio: can_retry,
                                can_retry_recording: matches!(kind, HUDErrorKind::EmptyTranscript),
                                can_open_mic_settings: false,
                                can_recheck_engine: can_recheck,
                                preserved_text: None,
                            });
                            if !in_sandbox {
                                self.is_floating_panel_visible = true;
                            }
                        }
                    }
                }
                AppMsg::TextProcessed {
                    request_id,
                    session,
                    preview_only,
                } => {
                    if request_id != self.active_request_id {
                        continue;
                    }
                    self.handle_transcription_session(session, true, preview_only, !preview_only);
                }
                AppMsg::SceneRebuilt {
                    request_id,
                    session_id,
                    session,
                } => {
                    if request_id != self.active_request_id {
                        continue;
                    }
                    let merge_info = match &self.hud_mode {
                        HUDMode::Candidates { session: cur, .. }
                            if cur.id == session_id && !cur.has_manual_edits =>
                        {
                            Some((
                                cur.cached_llm_polish.clone(),
                                cur.polish_rejected,
                                cur.is_polishing,
                                cur.llm_latency_ms,
                                cur.rewrite_engine_label.clone(),
                                cur.llm_status_note.clone(),
                                cur.raw_text.clone(),
                                cur.is_private_app,
                            ))
                        }
                        _ => None,
                    };
                    if let Some((
                        cur_cached,
                        cur_rejected,
                        cur_polishing,
                        cur_llm_ms,
                        cur_rw_label,
                        cur_note,
                        cur_raw,
                        cur_private,
                    )) = merge_info
                    {
                        let mut next = session;
                        let polish_changed =
                            cur_cached != next.cached_llm_polish || cur_rejected != next.polish_rejected;
                        if polish_changed {
                            let ext = if cur_rejected { None } else { cur_cached.as_deref() };
                            let formatted = ChineseFormatter::format_with_context(
                                &cur_raw,
                                next.scene,
                                &self.settings,
                                &self.entries,
                                ext,
                                next.action,
                                &next.context_for(&self.settings),
                            );
                            let assoc = if self.settings.enable_associations {
                                self.pipeline
                                    .suggest_associations(&formatted.primary_text, cur_private)
                            } else {
                                Vec::new()
                            };
                            show_formatted(&mut next, formatted, assoc);
                        }
                        next.is_polishing = cur_polishing;
                        next.polish_rejected = cur_rejected;
                        next.cached_llm_polish = cur_cached;
                        next.llm_latency_ms = if cur_rejected { None } else { cur_llm_ms };
                        next.rewrite_engine_label = if cur_rejected {
                            ui_text("本地安全规则")
                        } else {
                            cur_rw_label
                        };
                        next.llm_status_note = cur_note;
                        if let HUDMode::Candidates {
                            session: ref mut cur,
                            ..
                        } = self.hud_mode
                        {
                            *cur = next;
                        }
                        self.sync_pending_draft();
                    }
                }
                AppMsg::DirectPolishTimedOut {
                    request_id,
                    session,
                    in_sandbox,
                } => {
                    if request_id != self.polish_request_id || self.direct_polish_committed {
                        continue;
                    }
                    self.direct_polish_committed = true;
                    self.pending_direct_polish = None;
                    self.last_polish_failed = true;
                    self.last_polish_status = Some(ui_text("上次超时"));
                    let text = session.edited_text.clone();
                    let raw = session.raw_text.clone();
                    let style = session.primary_style;
                    self.perform_commit(session, text, raw, style, in_sandbox, false);
                    if let HUDMode::Committed(ref mut toast) = self.hud_mode {
                        toast.polish_pending = true;
                        toast.committed_at = Instant::now();
                    } else {
                        self.abort_polish_task();
                    }
                }
                AppMsg::DirectPolishFinished {
                    request_id,
                    session,
                    in_sandbox,
                    result,
                } => {
                    if request_id != self.polish_request_id {
                        continue;
                    }
                    self.polish_task = None;
                    if !self.direct_polish_committed {
                        self.direct_polish_committed = true;
                        self.pending_direct_polish = None;
                        match result {
                            Ok(Some(res)) if !res.text.trim().is_empty() && !res.bypassed_for_privacy => {
                                let formatted = ChineseFormatter::format_with_context(
                                    &session.raw_text,
                                    session.scene,
                                    &self.settings,
                                    &self.entries,
                                    Some(&res.text),
                                    session.action,
                                    &session.context_for(&self.settings),
                                );
                                let accepted = formatted.primary_style == CandidateStyle::AiPolished;
                                if accepted {
                                    self.record_polish_success(&res);
                                } else {
                                    let note = polish_issue(&formatted, session.action);
                                    self.last_polish_failed = true;
                                    self.last_polish_status = Some(note.clone());
                                    if session.action.is_some() {
                                        let mut session = session;
                                        session.cached_llm_polish = Some(res.text);
                                        session.llm_latency_ms = Some(res.latency_ms);
                                        session.rewrite_engine_label = res.engine_label;
                                        show_formatted(&mut session, formatted, Vec::new());
                                        self.insert_unpolished(session, in_sandbox, note);
                                        continue;
                                    }
                                }
                                let text = formatted.primary_text.clone();
                                let style = formatted.primary_style;
                                let raw = session.raw_text.clone();
                                self.perform_commit(session, text, raw, style, in_sandbox, false);
                                if !accepted {
                                    if let HUDMode::Committed(ref mut toast) = self.hud_mode {
                                        if let Some(text) = alternate_polish(&formatted).filter(|&t| t != toast.text) {
                                            toast.outcome_note = self.last_polish_status.clone().unwrap_or_default();
                                            toast.late_polished_text = Some(text.to_owned());
                                            toast.late_polish_label = Some(res.engine_label);
                                        }
                                    }
                                }
                            }
                            Err(err) => {
                                self.record_polish_failure(&err);
                                let reason = session.action.map(|a| action_failure(a, &err)).unwrap_or_default();
                                self.insert_unpolished(session, in_sandbox, showing_original(&reason));
                            }
                            _ => {
                                let reason = session.action.map(|a| action_text(a, "译文为空", "润色结果为空")).unwrap_or_default();
                                self.insert_unpolished(session, in_sandbox, showing_original(&reason));
                            }
                        }
                    } else if let HUDMode::Committed(ref mut toast) = self.hud_mode {
                        toast.polish_pending = false;
                        toast.committed_at = Instant::now();
                        match result {
                            Ok(Some(res)) if !res.text.trim().is_empty() && !res.bypassed_for_privacy => {
                                let formatted = ChineseFormatter::format_with_context(
                                    &session.raw_text,
                                    session.scene,
                                    &self.settings,
                                    &self.entries,
                                    Some(&res.text),
                                    session.action,
                                    &session.context_for(&self.settings),
                                );
                                let accepted = formatted.primary_style == CandidateStyle::AiPolished;
                                if accepted {
                                    if formatted.primary_text != toast.text {
                                        toast.late_polished_text = Some(formatted.primary_text);
                                        toast.late_polish_label = Some(res.engine_label.clone());
                                    }
                                    let engine_label = res.engine_label;
                                    let latency_ms = res.latency_ms;
                                    self.last_polish_failed = false;
                                    self.last_polish_status = Some(format!(
                                        "{engine_label} · {:.1}s",
                                        latency_ms as f64 / 1000.0
                                    ));
                                } else {
                                    self.last_polish_failed = true;
                                    let note = polish_issue(&formatted, session.action);
                                    self.last_polish_status = Some(note.clone());
                                    if let Some(text) = alternate_polish(&formatted).filter(|&t| t != toast.text) {
                                        toast.outcome_note = note;
                                        toast.late_polished_text = Some(text.to_owned());
                                        toast.late_polish_label = Some(res.engine_label);
                                    }
                                }
                            }
                            Err(err) => {
                                let short = err.short_label();
                                self.last_polish_failed = true;
                                self.last_polish_status = Some(ui_text_fmt("上次{0}", &[&short]));
                            }
                            _ => {}
                        }
                    }
                }
                AppMsg::CandidatePolishFinished {
                    request_id,
                    session_id,
                    result,
                } => {
                    if request_id != self.polish_request_id {
                        continue;
                    }
                    self.polish_task = None;
                    let current_matches = matches!(
                        self.hud_mode,
                        HUDMode::Candidates { ref session, .. } if session.id == session_id
                    );
                    if !current_matches {
                        continue;
                    }
                    match result {
                        Ok(Some(res)) if !res.text.trim().is_empty() && !res.bypassed_for_privacy => {
                            self.record_polish_success(&res);
                            let formatted_res = if let HUDMode::Candidates { ref session, .. } = self.hud_mode {
                                Some((
                                    session.has_manual_edits,
                                    session.polish_rejected,
                                    session.raw_text.clone(),
                                    session.scene,
                                    session.is_private_app,
                                    session.action,
                                    session.context_for(&self.settings),
                                ))
                            } else {
                                None
                            };
                            if let Some((has_edits, polish_rejected, raw, scene, is_private, action, context)) = formatted_res {
                                let formatted = ChineseFormatter::format_with_context(
                                    &raw,
                                    scene,
                                    &self.settings,
                                    &self.entries,
                                    Some(&res.text),
                                    action,
                                    &context,
                                );
                                let translated = action.and_then(DictationAction::language).is_some();
                                if has_edits || polish_rejected {
                                    if let HUDMode::Candidates { ref mut session, .. } = self.hud_mode {
                                        session.is_polishing = false;
                                        session.cached_llm_polish = Some(res.text.clone());
                                        session.llm_latency_ms = Some(res.latency_ms);
                                        if !session.polish_rejected {
                                            session.rewrite_engine_label = res.engine_label.clone();
                                        }
                                        let clean = formatted
                                            .candidates
                                            .iter()
                                            .find(|c| c.style == CandidateStyle::AiPolished)
                                            .map(|c| c.text.clone())
                                            .unwrap_or_else(|| res.text.clone());
                                        session.candidates.retain(|c| c.style != CandidateStyle::AiPolished);
                                        let pos = 1.min(session.candidates.len());
                                        session.candidates.insert(
                                            pos,
                                            CandidateItem::new(
                                                session.candidates.len() + 1,
                                                CandidateStyle::AiPolished,
                                                clean,
                                                false,
                                                false,
                                                Some(ui_text(if translated { "译文" } else { "AI 润色" })),
                                            ),
                                        );
                                    }
                                    self.show_banner(
                                        ui_text(if translated { "翻译已完成，可在「其他候选」中切换" }
                                                else { "AI 润色已完成，可在「其他候选」中切换" }),
                                        false,
                                    );
                                } else {
                                    let assoc = if self.settings.enable_associations {
                                        self.pipeline.suggest_associations(&formatted.primary_text, is_private)
                                    } else {
                                        Vec::new()
                                    };
                                    let issue = (formatted.primary_style != CandidateStyle::AiPolished)
                                        .then(|| polish_issue(&formatted, action));
                                    if let HUDMode::Candidates { ref mut session, .. } = self.hud_mode {
                                        show_formatted(session, formatted, assoc);
                                        session.rewrite_engine_label = res.engine_label.clone();
                                        session.llm_latency_ms = Some(res.latency_ms);
                                        session.cached_llm_polish = Some(res.text.clone());
                                        session.is_polishing = false;
                                        session.llm_status_note = None;
                                    }
                                    if let Some(note) = issue {
                                        self.last_polish_failed = true;
                                        self.last_polish_status = Some(note.clone());
                                        self.candidate_warning = Some((note, Instant::now()));
                                    }
                                    self.sync_pending_draft();
                                }
                            }
                        }
                        Err(err) => {
                            let short = err.short_label();
                            self.record_polish_failure(&err);
                            let mut action = None;
                            if let HUDMode::Candidates { ref mut session, .. } = self.hud_mode {
                                session.is_polishing = false;
                                session.llm_status_note = Some(short.clone());
                                action = session.action;
                            }
                            self.candidate_warning = Some((
                                action.map_or_else(|| ui_text_fmt("AI 润色失败（{0}），已保留听写内容", &[&short]),
                                                   |a| showing_original(&action_failure(a, &err))),
                                Instant::now(),
                            ));
                        }
                        _ => {
                            if let HUDMode::Candidates { ref mut session, .. } = self.hud_mode {
                                session.is_polishing = false;
                            }
                        }
                    }
                }
                AppMsg::RewriteTested { request_id, outcome } => {
                    if request_id != self.rewrite_test_request_id {
                        continue;
                    }
                    self.is_testing_rewrite = false;
                    self.rewrite_test_task = None;
                    let name = self.settings.active_rewrite_preset().localized_short_title();
                    if outcome.ok {
                        if let Some(ref note) = outcome.quality_note {
                            self.last_polish_failed = true;
                            self.last_polish_status = Some(note.clone());
                        } else {
                            self.last_polish_failed = false;
                            self.last_polish_status = Some(format!(
                                "{name} · {:.1}s",
                                outcome.latency_ms as f64 / 1000.0
                            ));
                        }
                    } else {
                        self.last_polish_failed = true;
                        self.last_polish_status = Some(ui_text("测试失败"));
                    }
                    self.rewrite_test_outcome = Some(outcome);
                }
                AppMsg::LocalLLMProbed {
                    request_id,
                    preset_id,
                    result,
                } => {
                    if request_id != self.local_llm_probe_request_id
                        || self.settings.rewrite_preset_id != preset_id
                    {
                        continue;
                    }
                    self.is_probing_local_llm = false;
                    self.local_llm_probe_task = None;
                    if result.reachable {
                        let ep = result.endpoint.clone();
                        let first_model = result.models.first().cloned();
                        self.update_rewrite_config(&preset_id, |c| {
                            if let Some(ref e) = ep {
                                c.endpoint = e.clone();
                            }
                            if c.model.trim().is_empty() {
                                if let Some(ref m) = first_model {
                                    c.model = m.clone();
                                }
                            }
                        });
                    }
                    self.local_llm_probe_result = Some(result);
                }
                AppMsg::LocalServiceToggled { enabled, result } => {
                    self.changing_local_service = false;
                    match result {
                        Ok(()) => {
                            self.local_service_message = None;
                            self.show_banner(
                                ui_text(if enabled { "等待常驻服务连接" } else { "已关闭本机千问常驻服务" }),
                                false,
                            );
                        }
                        Err(err) => {
                            self.local_service_message = Some(err.clone());
                            self.show_banner(err, false);
                        }
                    }
                    self.refresh_engine_health();
                }
                AppMsg::UpdateChecked { manual, result } => {
                    self.checking_updates = false;
                    let persist_cache = env_update_api_base().is_none();
                    match result {
                        Ok(Some(release)) if release.is_newer_than(APP_VERSION) => {
                            if persist_cache {
                                self.ui_preferences.last_release_check = Some(Utc::now());
                                self.ui_preferences.cached_release = Some(release.clone());
                                self.persist_ui_preferences();
                            }
                            let tag_changed = self
                                .available_release
                                .as_ref()
                                .map(|r| r.tag_name.as_str())
                                != Some(release.tag_name.as_str());
                            let already_dismissed =
                                self.dismissed_update_tag.as_deref() == Some(release.tag_name.as_str());
                            if !self.update_state.is_active() && !self.update_state.is_ready() {
                                if tag_changed {
                                    self.update_state = UpdateDownloadState::Idle;
                                }
                                self.available_release = Some(release);
                            }
                            if manual || !already_dismissed {
                                self.show_update_dialog = true;
                            }
                        }
                        Ok(_) => {
                            if persist_cache {
                                self.ui_preferences.last_release_check = Some(Utc::now());
                                self.ui_preferences.cached_release = None;
                                self.persist_ui_preferences();
                            }
                            if !self.update_state.is_active() && !self.update_state.is_ready() {
                                self.available_release = None;
                            }
                            if manual {
                                self.show_banner(
                                    ui_text_fmt("清语 {0} 已是最新正式版", &[APP_VERSION]),
                                    false,
                                );
                            }
                        }
                        Err(_) => {
                            if manual {
                                self.show_banner(ui_text("暂时无法检查更新，请稍后重试"), false);
                            }
                        }
                    }
                }
                AppMsg::UpdateDownloadProgress { id, downloaded, total } => {
                    if id == self.update_download_id && self.update_state.is_active() {
                        self.update_state = if total > 0 && downloaded >= total {
                            UpdateDownloadState::Verifying
                        } else {
                            UpdateDownloadState::Downloading { downloaded, total }
                        };
                    }
                }
                AppMsg::UpdateDownloadFinished { id, installer_path, result } => {
                    if id != self.update_download_id {
                        continue;
                    }
                    self.update_download_task = None;
                    match result {
                        Ok(()) => {
                            if self.windows_install_dir.is_none() {
                                self.update_state = UpdateDownloadState::Failed(ui_text(
                                    "当前为便携版，暂不支持自动覆盖升级。请前往 GitHub 页面下载新版压缩包并解压替换。",
                                ));
                                self.cleanup_update_work_dir();
                                continue;
                            }
                            if self.is_dictation_busy() {
                                self.update_state = UpdateDownloadState::ReadyToInstall(installer_path);
                                continue;
                            }
                            self.install_downloaded_update(installer_path);
                            if self.is_quitting {
                                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                            }
                        }
                        Err(msg) => {
                            self.update_state = UpdateDownloadState::Failed(msg);
                            self.show_update_dialog = true;
                            self.cleanup_update_work_dir();
                        }
                    }
                }
                AppMsg::Corrected(epoch, results) => {
                    if epoch == self.learning_epoch { self.learn_from(results); }
                }
                AppMsg::Judged(epoch, pairs, hasty) => {
                    if epoch == self.learning_epoch { self.learn_pairs(&pairs, hasty, true); }
                }
                AppMsg::DoubtsFound { request, doubts } => self.doubts_found(request, doubts),
                AppMsg::Hotkey(ev) => match ev {
                    HotkeyEvent::CancelCapture => self.end_hotkey_capture(),
                    HotkeyEvent::CancelDictation(session) => {
                        if session == self.active_request_id { self.cancel_dictation_by_key(); }
                    }
                    HotkeyEvent::Captured(mut binding) => {
                        if self.capturing_hotkey {
                            if self.capturing_cancel_key {
                                binding.hold = false;
                            } else if !binding.is_modifier() {
                                let prior = self.capturing_action
                                    .map_or(self.settings.custom_hotkey, |a| self.settings.hotkey_for(a));
                                binding.hold = prior.is_some_and(|k| k.hold);
                            }
                            self.hotkey_draft = Some(binding);
                        }
                    }
                    HotkeyEvent::TogglePressed => self.toggle_recording(false),
                    HotkeyEvent::HoldStarted => {
                        if !self.recorder.is_recording() {
                            self.start_recording(false);
                        }
                    }
                    HotkeyEvent::HoldEnded => {
                        if self.recorder.is_recording() {
                            self.stop_recording_and_transcribe();
                        }
                    }
                    HotkeyEvent::ActionToggled(action) => {
                        if self.switch_action(action) {
                            self.stop_recording_and_transcribe();
                        } else {
                            self.begin_recording(false, None, Some(action));
                        }
                    }
                    HotkeyEvent::ActionHoldStarted(action) => {
                        if !self.switch_action(action) { self.begin_recording(false, None, Some(action)); }
                    }
                    // Releasing the key held to talk ends the recording as usual.
                    HotkeyEvent::ActionDuringHold(action) => { self.switch_action(action); }
                    HotkeyEvent::ToggledDuringHold => {
                        if self.recorder.is_recording() {
                            let bundle_id = self.locked_focus.as_ref().map(|f| f.target.bundle_id.clone()).unwrap_or_default();
                            self.recording_action = self.everyday_action(&bundle_id);
                        } else {
                            self.toggle_recording(false);
                        }
                    }
                },
                AppMsg::Tray(ev) => match ev {
                    TrayEvent::TogglePopover { anchor_x, anchor_y } => {
                        self.tray_anchor = (anchor_x, anchor_y);
                        // Clicking the icon while the popover is open first takes its focus away,
                        // which already closes it. Do not let the same click open it again.
                        let closed_by_this_click = self
                            .tray_blur_closed_at
                            .take()
                            .is_some_and(|at| at.elapsed() < TRAY_REOPEN_GUARD);
                        if self.tray_popover_open || closed_by_this_click {
                            self.close_tray_popover();
                        } else {
                            self.tray_popover_open = true;
                        }
                    }
                    TrayEvent::SessionPaused => {
                        self.interrupt_recording(ui_text("电脑睡眠或锁屏，录音已自动停止。请核对后上屏。"));
                    }
                    TrayEvent::OpenMainWindow => {
                        self.close_tray_popover();
                        self.main_window_visible = true;
                        if cfg!(not(windows)) {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                        }
                        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                    }
                    TrayEvent::ToggleDictation => {
                        let target = take_tray_captured_window();
                        self.close_tray_popover();
                        self.toggle_recording_into(target);
                    }
                    TrayEvent::ToggleLauncher => {
                        self.close_tray_popover();
                        self.launcher = if self.launcher == LauncherState::Closed {
                            LauncherState::Compact
                        } else {
                            LauncherState::Closed
                        };
                    }
                    TrayEvent::Quit => {
                        self.is_quitting = true;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                },
            }
        }
        self.sync_pending_draft();
    }

    // MARK: - Recording & Dictation

    pub fn toggle_recording(&mut self, in_sandbox: bool) {
        if self.recorder.is_recording() {
            self.stop_recording_and_transcribe();
        } else {
            self.start_recording(in_sandbox);
        }
    }

    /// Toggles dictation from a surface that steals the foreground itself (tray menu, tray popover,
    /// expanded launcher). `target` is the window the user was working in before they opened it.
    pub fn toggle_recording_into(&mut self, target: Option<usize>) {
        if self.recorder.is_recording() {
            self.stop_recording_and_transcribe();
        } else {
            self.begin_recording(false, target, None);
        }
    }

    pub fn start_recording(&mut self, in_sandbox: bool) {
        self.begin_recording(in_sandbox, None, None);
    }

    pub fn retry_recording(&mut self) {
        self.begin_recording(self.preserved_audio_sandbox, None, self.recording_action);
    }

    /// Pressed during a dictation, a feature shortcut changes what happens to that one. The last key pressed wins.
    fn switch_action(&mut self, action: DictationAction) -> bool {
        if self.recorder.is_recording() {
            self.recording_action = Some(action);
        }
        self.recorder.is_recording()
    }

    /// For the ordinary key. It keeps working in private apps, where nothing is sent to a model.
    pub fn everyday_action(&self, bundle_id: &str) -> Option<DictationAction> {
        self.settings.everyday_action().filter(|_| !self.settings.is_private_app(bundle_id))
    }

    fn action_problem(&self, bundle_id: &str) -> Option<String> {
        if self.settings.is_private_app(bundle_id) {
            return Some(ui_text("隐私应用里的内容不发给大模型"));
        }
        (!self.pipeline.is_rewrite_configured(None, None))
            .then(|| ui_text("请先在「识别与润色」的 AI 润色里选好服务并填写 Key"))
    }

    fn begin_recording(&mut self, in_sandbox: bool, preferred_hwnd: Option<usize>, action: Option<DictationAction>) {
        self.window_context.cancel();
        self.settle_edits();
        self.end_xasr_preview();
        self.draft_interrupted = false;
        let focus = if in_sandbox {
            None
        } else {
            resolve_dictation_focus(preferred_hwnd)
        };

        // Password-field check BEFORE starting recording!
        if let Some(ref snap) = focus {
            if snap.is_password {
                self.set_aside_unfinished();
                self.hud_mode = HUDMode::Error(HUDErrorInfo {
                    kind: HUDErrorKind::Generic,
                    title: ui_text("已暂停录音"),
                    message: ui_text("当前位于密码输入框，为保护隐私已暂停听写。"),
                    location: EngineLocation::Local,
                    can_retry_audio: false,
                    can_retry_recording: false,
                    can_open_mic_settings: false,
                    can_recheck_engine: false,
                    preserved_text: None,
                });
                self.is_floating_panel_visible = true;
                return;
            }
        }

        // Checked before the microphone opens, so nobody dictates a passage that cannot be handled.
        let bundle_id = focus.as_ref().map(|f| f.target.bundle_id.clone()).unwrap_or_default();
        let action = action.or_else(|| self.everyday_action(&bundle_id));
        if let Some((action, problem)) = action.and_then(|a| Some((a, self.action_problem(&bundle_id)?))) {
            self.set_aside_unfinished();
            self.hud_mode = HUDMode::Error(HUDErrorInfo {
                kind: HUDErrorKind::Generic,
                title: action_text(action, "现在不能翻译", "现在不能润色"),
                message: ui_text_fmt("未开始录音。{0}。", &[&problem]),
                location: EngineLocation::Local,
                can_retry_audio: false,
                can_retry_recording: false,
                can_open_mic_settings: false,
                can_recheck_engine: false,
                preserved_text: None,
            });
            self.is_floating_panel_visible = true;
            return;
        }

        let destination = AudioDestination::resolve(
            &self.settings,
            focus.as_ref().map(|f| f.target.bundle_id.as_str()),
        );
        let location = destination.location;
        let app_name = if in_sandbox {
            ui_text("沙盒试写区")
        } else {
            focus
                .as_ref()
                .map(|f| f.target.app_name.clone())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| ui_text("当前窗口"))
        };
        let scene = if in_sandbox {
            self.sandbox_scene
        } else if self.settings.default_scene == SceneMode::Auto {
            let bid = focus.as_ref().map(|f| f.target.bundle_id.as_str()).unwrap_or("");
            qingyu_core::AppSceneDetector::detect(bid, &app_name)
        } else {
            self.settings.default_scene
        };

        self.mic_permission = AudioRecorder::check_permission();
        if matches!(self.mic_permission, MicPermissionStatus::Denied | MicPermissionStatus::Restricted) {
            self.set_aside_unfinished();
            self.hud_mode = HUDMode::Error(HUDErrorInfo {
                kind: HUDErrorKind::NoMicrophone,
                title: ui_text("需要麦克风权限"),
                message: ui_text("请在系统设置中允许清语访问麦克风后再开始听写。"),
                location,
                can_retry_audio: false,
                can_retry_recording: false,
                can_open_mic_settings: true,
                can_recheck_engine: false,
                preserved_text: None,
            });
            if !in_sandbox {
                self.is_floating_panel_visible = true;
            }
            return;
        }

        let is_private_target = !in_sandbox && focus.is_some() && self.settings.is_private_app(&bundle_id);
        if let Err(err) = self.recorder.start(is_private_target) {
            self.set_aside_unfinished();
            self.recording_action = action;
            self.hud_mode = HUDMode::Error(HUDErrorInfo {
                kind: HUDErrorKind::NoMicrophone,
                title: ui_text("无法启动录音"),
                message: err,
                location,
                can_retry_audio: false,
                can_retry_recording: true,
                can_open_mic_settings: true,
                can_recheck_engine: false,
                preserved_text: None,
            });
            if !in_sandbox {
                self.is_floating_panel_visible = true;
            }
            return;
        }

        self.recorder.set_preserve_on_panic(!in_sandbox && !is_private_target);
        if self.system_hooks_enabled && !is_private_target {
            let pipeline = Arc::clone(&self.pipeline);
            self.runtime.spawn(async move { pipeline.preconnect(&bundle_id, action.is_some()).await });
        }
        self.preserve_pending_direct_polish();
        self.set_aside_unfinished();
        self.detach_transcription();
        self.recording_action = action;
        self.interruption_notice = None;
        if destination.mode == ASREngineMode::LocalQwenHTTP && self.uses_xasr() {
            if let Some(path) = self.recorder.current_path() {
                let client = LocalQwenASRClient::new(&self.settings.local_qwen_url, 3.0, false);
                if self.can_preview_xasr() && self.settings.xasr_inline_preview
                    && (in_sandbox || (self.settings.commit_style == CommitStyle::DirectWithUndo
                        && !is_private_target && focus.is_some())) {
                    self.xasr_preview = Some(crate::xasr_preview::XasrPreview::start(
                        &self.runtime, client, path, focus.clone(), in_sandbox.then(|| self.sandbox_raw_input.clone())));
                } else {
                    self.runtime.spawn(async move { client.start_xasr_stream(&path).await });
                }
            }
        }

        if self.system_hooks_enabled && !is_private_target && self.settings.use_window_context
            && self.settings.fix_sound_alikes && scene != SceneMode::Coding
            && action.and_then(DictationAction::language).is_none() {
            if let Some(snapshot) = focus.as_ref() {
                self.window_context.start(snapshot.clone(), Arc::clone(&self.store));
            }
        }
        self.locked_focus = focus;
        self.recording_in_sandbox = in_sandbox;
        self.recording_commit_style = Some(self.settings.commit_style);
        self.recording_destination = Some(destination);
        self.active_request_id = Uuid::new_v4();
        self.active_transcription_audio = None;
        self.abort_active_task();
        self.abort_polish_task();
        self.hud_mode = HUDMode::Recording {
            app_name,
            scene,
            location,
        };
        if (self.settings.ai_polish_enabled || action.is_some()) && !is_private_target {
            let preset = self.settings.active_rewrite_preset().clone();
            if preset.is_local {
                let cfg = self.settings.rewrite_config(Some(&preset.id));
                self.runtime.spawn(async move {
                    OpenAICompatibleLLMRewriteProvider::warmup_local(&preset, &cfg).await;
                });
            }
        }
        self.sync_pending_draft();
        if !in_sandbox && self.settings.show_floating_hud {
            self.is_floating_panel_visible = true;
        }
        self.update_tray_labels();
    }

    fn end_xasr_preview(&mut self) {
        if let Some(live) = self.xasr_preview.take() {
            if !live.withdraw(&mut self.sandbox_raw_input) {
                self.draft_interrupted = true;
            }
        }
    }

    /// The microphone must not stay open unattended. Keep what was said, and let the user confirm it.
    fn interrupt_recording(&mut self, notice: String) {
        if !self.recorder.is_recording() {
            return;
        }
        self.recording_commit_style = Some(CommitStyle::CandidateBar);
        self.show_banner(notice.clone(), false);
        self.interruption_notice = Some(notice);
        self.stop_recording_and_transcribe();
    }

    /// Moves what the HUD still holds to a safe place before something else takes it over.
    fn set_aside_unfinished(&mut self) {
        if std::mem::take(&mut self.preserved_audio_delete_on_success) {
            if let Some(path) = self.preserved_audio_path.take() {
                let audio = RecoveredAudio {
                    path,
                    duration_ms: self.preserved_audio_duration_ms,
                    sandbox: self.preserved_audio_sandbox,
                    destination: self.preserved_audio_destination.take(),
                    focus: self.locked_focus.clone(),
                    action: self.recording_action,
                };
                self.keep_unrecognized(audio);
            }
        }
        self.preserved_audio_path = None;
        self.preserved_audio_destination = None;

        let (session, text) = match &self.hud_mode {
            HUDMode::Candidates { session, committed_once: false, .. } => (session, &session.edited_text),
            HUDMode::FocusMismatch(prompt) => (&prompt.session, &prompt.text),
            _ => return,
        };
        // Text typed into the sandbox is still there; only speech can be lost.
        let typed = self.recording_in_sandbox && session.target.is_none() && session.audio_duration_ms == 0;
        if typed || text.trim().is_empty() {
            return;
        }
        let (session, text) = (session.clone(), text.clone());
        self.save_uninserted(&session, &text, ui_text("上一段文字尚未上屏，已保存到历史记录"));
    }

    fn save_uninserted(&mut self, session: &CandidateSession, text: &str, notice: String) -> bool {
        if session.is_private_app || self.settings.is_private_app(&session.active_bundle_id) {
            self.unconfirmed_private_text.push_back((session.active_app_name.clone(), text.to_owned()));
            return true;
        }
        // Not `last_history_record_id`: undo and "restore original" must keep pointing at the last insertion.
        let record = Self::history_record(session, &session.raw_text, text, session.primary_style);
        let saved = self.store.lock().is_ok_and(|mut store| {
            store.record_usage(text);
            store.append_history(record)
        });
        self.sync_from_store();
        if saved {
            self.show_banner(notice, false);
        }
        saved
    }

    fn keep_unrecognized(&mut self, mut audio: RecoveredAudio) {
        if let Some(kept) = AudioRecorder::preserve_recording(&audio.path) {
            audio.path = kept;
        }
        if audio.path.is_file() {
            self.recovered_audio_files.push(audio);
        }
    }

    /// Lets the previous dictation finish on its own. It must never type over the next one.
    fn detach_transcription(&mut self) {
        let Some((path, duration_ms, sandbox, destination)) = self.active_transcription_audio.take() else {
            return;
        };
        let Some(task) = self.active_task.take() else {
            return;
        };
        let audio = RecoveredAudio {
            path,
            duration_ms,
            sandbox,
            destination: Some(destination),
            focus: self.locked_focus.clone(),
            action: self.recording_action,
        };
        self.finishing.insert(self.active_request_id, FinishingDictation { task, audio, polishing: false });
    }

    fn run_action_in_background(&mut self, request_id: Uuid, audio: RecoveredAudio, mut session: CandidateSession) {
        let (pipeline, tx) = (Arc::clone(&self.pipeline), self.tx.clone());
        let (repaint, hwnd_shared) = (Arc::clone(&self.repaint_ctx), Arc::clone(&self.main_hwnd_shared));
        let (audio_path, in_sandbox, action) = (audio.path.clone(), audio.sandbox, audio.action);
        self.in_flight_owned_audio.insert(audio_path.clone());
        let task = self.runtime.spawn(async move {
            let result = pipeline.run_llm_polish(&session.raw_text, session.scene, &session.active_bundle_id,
                                                 Duration::from_secs(12), session.action).await;
            if let Ok(Some(res)) = result {
                if !res.text.trim().is_empty() && !res.bypassed_for_privacy {
                    session.cached_llm_polish = Some(res.text);
                    session.rewrite_engine_label = res.engine_label;
                    session.llm_latency_ms = Some(res.latency_ms);
                    session = pipeline.rebuild_session(&session, session.scene).await;
                }
            }
            let _ = tx.send(AppMsg::Transcribed {
                request_id, audio_path, in_sandbox, result: Ok((session, false)), delete_on_success: true, action,
            });
            if let Ok(g) = repaint.lock() {
                if let Some(c) = g.as_ref() { c.request_repaint(); }
            }
            wake_window_paint(hwnd_shared.load(Ordering::SeqCst));
        });
        self.finishing.insert(request_id, FinishingDictation { task, audio, polishing: true });
    }

    fn finish_in_background(&mut self, audio: RecoveredAudio, result: Result<(CandidateSession, bool), ASRError>) {
        match result {
            Ok((session, _)) => {
                let text = session.edited_text.clone();
                if !text.trim().is_empty()
                    && self.save_uninserted(&session, &text, ui_text("上一段听写已保存到历史记录")) {
                    AudioRecorder::cleanup_file(&audio.path);
                } else {
                    self.keep_unrecognized(audio);
                    self.show_banner(ui_text("上一段录音识别失败，录音已保留"), false);
                }
            }
            Err(ASRError::EmptyTranscript) if audio.duration_ms < 10_000 => AudioRecorder::cleanup_file(&audio.path),
            Err(_) => {
                self.keep_unrecognized(audio);
                self.show_banner(ui_text("上一段录音识别失败，录音已保留"), false);
            }
        }
    }

    pub fn retry_recovered_audio(&mut self) {
        if self.is_dictation_active() || self.recovered_audio_files.is_empty() {
            return;
        }
        let audio = &self.recovered_audio_files[0];
        let destination = audio.destination.clone().unwrap_or_else(|| AudioDestination {
            mode: ASREngineMode::LocalQwenHTTP,
            endpoint: String::new(),
            location: EngineLocation::Local,
        });
        let bundle_id = audio.focus.as_ref().map(|f| f.target.bundle_id.as_str());
        if !destination.permits(&AudioDestination::resolve(&self.settings, bundle_id)) {
            self.show_banner(ui_text("这段录音不会发送给当前的在线服务，请先切换到本机引擎再重试。"), false);
            return;
        }
        let audio = self.recovered_audio_files.remove(0);
        self.locked_focus = audio.focus;
        self.recording_in_sandbox = audio.sandbox;
        self.recording_action = audio.action;
        self.recording_commit_style = Some(CommitStyle::CandidateBar);
        self.preserved_audio_duration_ms = audio.duration_ms;
        self.preserved_audio_destination = Some(destination.clone());
        self.preserved_audio_sandbox = audio.sandbox;
        if audio.sandbox {
            self.selected_tab = AppTab::Sandbox;
        }
        self.start_transcription(audio.path, audio.duration_ms, audio.sandbox, destination, true);
    }

    pub fn stop_recording_and_transcribe(&mut self) {
        let spelling_context = self.window_context.take();
        if let Some(live) = &mut self.xasr_preview { live.freeze(); }
        if !self.recorder.is_recording() {
            return;
        }
        let in_sandbox = self.recording_in_sandbox;
        let dest = self
            .recording_destination
            .clone()
            .unwrap_or_else(|| self.current_audio_destination(in_sandbox));
        let recorded: Option<RecordedAudio> = match self.recorder.stop() {
            Ok(r) => r,
            Err(err) => {
                self.hud_mode = HUDMode::Error(HUDErrorInfo {
                    kind: HUDErrorKind::Generic,
                    title: ui_text("录音失败"),
                    message: err,
                    location: dest.location,
                    can_retry_audio: false,
                    can_retry_recording: true,
                    can_open_mic_settings: false,
                    can_recheck_engine: false,
                    preserved_text: None,
                });
                if !in_sandbox {
                    self.is_floating_panel_visible = true;
                }
                self.update_tray_labels();
                return;
            }
        };
        self.update_tray_labels();

        let Some(audio) = recorded else {
            self.dismiss_hud();
            return;
        };

        let duration_ms = (audio.duration_secs * 1000.0).round() as i64;
        self.preserved_audio_duration_ms = duration_ms;
        self.preserved_audio_destination = Some(dest.clone());
        self.preserved_audio_sandbox = in_sandbox;
        self.transcribe_captured(audio.path, duration_ms, in_sandbox, dest, true, spelling_context);
    }

    pub fn transcribe_local_audio_file(&mut self, path: PathBuf) {
        if self.recorder.is_recording() { return; }
        self.set_aside_unfinished();
        self.detach_transcription();
        let dest = AudioDestination::resolve(&self.settings, None);
        self.recording_action = None;
        self.locked_focus = None;
        self.recording_in_sandbox = true;
        self.recording_commit_style = Some(self.settings.commit_style);
        self.preserved_audio_duration_ms = 0;
        self.preserved_audio_destination = Some(dest.clone());
        self.preserved_audio_sandbox = true;
        self.start_transcription(path, 0, true, dest, false);
    }

    fn start_transcription(
        &mut self,
        audio_path: PathBuf,
        duration_ms: i64,
        in_sandbox: bool,
        dest: AudioDestination,
        delete_on_success: bool,
    ) {
        // A retry or a file never reuses another recording's window.
        self.transcribe_captured(audio_path, duration_ms, in_sandbox, dest, delete_on_success, Default::default());
    }

    fn transcribe_captured(
        &mut self, audio_path: PathBuf, duration_ms: i64, in_sandbox: bool, dest: AudioDestination,
        delete_on_success: bool, spelling_context: qingyu_core::SpellingContext,
    ) {
        let current_dest = self.current_audio_destination(in_sandbox);
        if !dest.permits(&current_dest) {
            let retry = audio_path.is_file();
            self.preserved_audio_path = retry.then_some(audio_path);
            self.preserved_audio_duration_ms = duration_ms;
            self.preserved_audio_sandbox = in_sandbox;
            self.preserved_audio_delete_on_success = delete_on_success;
            self.preserved_audio_destination = Some(dest.clone());
            self.hud_mode = HUDMode::Error(HUDErrorInfo {
                kind: HUDErrorKind::Generic,
                title: ui_text("引擎已切换"),
                message: ui_text("录音期间识别引擎已切换为其他云端服务，已取消发送以保护隐私。"),
                location: dest.location,
                can_retry_audio: retry,
                can_retry_recording: true,
                can_open_mic_settings: false,
                can_recheck_engine: false,
                preserved_text: None,
            });
            if !in_sandbox {
                self.is_floating_panel_visible = true;
            }
            return;
        }

        let req_id = Uuid::new_v4();
        self.active_request_id = req_id;
        self.preserve_pending_direct_polish();
        self.abort_active_task();
        self.abort_polish_task();
        if delete_on_success {
            self.in_flight_owned_audio.insert(audio_path.clone());
            self.active_transcription_audio =
                Some((audio_path.clone(), duration_ms, in_sandbox, dest.clone()));
        } else {
            self.active_transcription_audio = None;
        }
        // Report the engine that will really run: local for private apps even when a cloud provider
        // is selected, and the current one if the user moved to a local engine while recording.
        self.hud_mode = HUDMode::Transcribing {
            engine_label: self
                .local_asr_label(current_dest.mode)
                .map_or_else(|| current_dest.mode.short_title(), str::to_owned),
            location: current_dest.location,
            is_polishing: false,
        };
        if !in_sandbox && self.settings.show_floating_hud {
            self.is_floating_panel_visible = true;
        }

        let pipeline = Arc::clone(&self.pipeline);
        let tx = self.tx.clone();
        let repaint = Arc::clone(&self.repaint_ctx);
        let hwnd_shared = Arc::clone(&self.main_hwnd_shared);
        let target = if in_sandbox {
            None
        } else {
            self.locked_focus.as_ref().map(|f| f.target.clone())
        };
        let active_app_name = if in_sandbox {
            ui_text("沙盒试写区")
        } else {
            target
                .as_ref()
                .map(|t| t.app_name.clone())
                .unwrap_or_else(|| ui_text("当前窗口"))
        };
        let active_bundle_id = target
            .as_ref()
            .map(|t| t.bundle_id.clone())
            .unwrap_or_else(|| "local.qingyu.sandbox".to_string());
        let scene_override = if in_sandbox { Some(self.sandbox_scene) } else { None };
        let action = self.recording_action;

        self.active_task = Some(self.runtime.spawn(async move {
            let result = match pipeline
                .transcribe_audio_only(&audio_path, &active_bundle_id, target.as_ref())
                .await
            {
                Ok((asr, asr_changed)) => {
                    let rule_session = pipeline
                        .build_rule_session(
                            ProcessTextRequest {
                                raw_text: asr.text,
                                audio_duration_ms: duration_ms,
                                asr_latency_ms: asr.latency_ms,
                                asr_engine_label: asr.engine_label,
                                engine_location: asr.location,
                                active_app_name,
                                active_bundle_id,
                                target,
                                scene_override,
                                local_rules_only: true,
                            },
                            RuleSessionOptions { action, spelling_context, ..Default::default() },
                        )
                        .await;
                    Ok((rule_session, asr_changed))
                }
                Err(err) => Err(err),
            };
            let _ = tx.send(AppMsg::Transcribed {
                request_id: req_id,
                audio_path,
                in_sandbox,
                result,
                delete_on_success,
                action,
            });
            if let Ok(g) = repaint.lock() {
                if let Some(c) = g.as_ref() {
                    c.request_repaint();
                }
            }
            wake_window_paint(hwnd_shared.load(Ordering::SeqCst));
        }));
    }

    pub fn retry_preserved_audio(&mut self) {
        let Some(path) = self.preserved_audio_path.clone() else {
            return;
        };
        let Some(dest) = self.preserved_audio_destination.clone() else {
            return;
        };
        self.start_transcription(
            path,
            self.preserved_audio_duration_ms,
            self.preserved_audio_sandbox,
            dest,
            self.preserved_audio_delete_on_success,
        );
    }

    fn clear_preserved_audio(&mut self) {
        let owned = self.preserved_audio_delete_on_success;
        self.preserved_audio_delete_on_success = false;
        if let Some(path) = self.preserved_audio_path.take() {
            if owned {
                AudioRecorder::cleanup_file(&path);
            }
        }
        self.preserved_audio_destination = None;
    }

    pub fn simulate_raw_text(&mut self, raw: &str, scene: SceneMode, preview_only: bool) {
        let trimmed = raw.trim();
        if trimmed.is_empty() || self.recorder.is_recording() {
            return;
        }
        self.preserve_pending_direct_polish();
        self.set_aside_unfinished();
        self.detach_transcription();
        let req_id = Uuid::new_v4();
        self.active_request_id = req_id;
        self.abort_active_task();
        self.abort_polish_task();
        self.recording_in_sandbox = true;
        self.recording_action = None;
        self.recording_commit_style = None;
        self.locked_focus = None;
        let pipeline = Arc::clone(&self.pipeline);
        let tx = self.tx.clone();
        let repaint = Arc::clone(&self.repaint_ctx);
        let hwnd_shared = Arc::clone(&self.main_hwnd_shared);
        let raw_owned = trimmed.to_string();
        self.active_task = Some(self.runtime.spawn(async move {
            let mut req = ProcessTextRequest::new(raw_owned);
            req.scene_override = Some(scene);
            req.local_rules_only = true;
            let session = pipeline
                .build_rule_session(req, RuleSessionOptions::default())
                .await;
            let _ = tx.send(AppMsg::TextProcessed {
                request_id: req_id,
                session,
                preview_only,
            });
            if let Ok(g) = repaint.lock() {
                if let Some(c) = g.as_ref() {
                    c.request_repaint();
                }
            }
            wake_window_paint(hwnd_shared.load(Ordering::SeqCst));
        }));
    }

    pub fn load_demo_sample(&mut self, sample: &DemoSample) {
        self.sandbox_raw_input = sample.raw_text.to_string();
        self.sandbox_scene = sample.scene;
        self.simulate_raw_text(sample.raw_text, sample.scene, false);
    }

    fn handle_transcription_session(
        &mut self,
        mut session: CandidateSession,
        in_sandbox: bool,
        preview_only: bool,
        allow_auto_polish: bool,
    ) {
        if preview_only {
            self.sandbox_text = session.edited_text.clone();
            self.update_sandbox_live_associations();
            self.hud_mode = HUDMode::Candidates {
                session,
                active_drawer: None,
                committed_once: false,
            };
            return;
        }

        let will_polish = allow_auto_polish
            && if session.action.is_some() {
                self.pipeline.should_run_action(&session.raw_text, &session.active_bundle_id)
            } else {
                self.pipeline.should_auto_polish_with_duration(
                    &session.raw_text,
                    session.scene,
                    &session.active_bundle_id,
                    session.audio_duration_ms,
                )
            };
        if session.action.is_some() && !will_polish {
            let reason = self.action_problem(&session.active_bundle_id)
                .unwrap_or_else(|| ui_text("识别设置刚刚变了，这段没有发给大模型"));
            self.insert_unpolished(session, in_sandbox, showing_original(&reason));
            return;
        }

        let commit_style = self.recording_commit_style.take().unwrap_or(self.settings.commit_style);
        if commit_style == CommitStyle::DirectWithUndo && self.settings.commit_style == CommitStyle::DirectWithUndo
            && !session.is_private_app {
            if will_polish {
                self.start_direct_polish(session, in_sandbox);
                return;
            }
            let text = session.edited_text.clone();
            let raw = session.raw_text.clone();
            let style = session.primary_style;
            self.perform_commit(session, text, raw, style, in_sandbox, false);
        } else {
            let session_for_polish = if will_polish {
                session.is_polishing = true;
                Some(session.clone())
            } else {
                None
            };
            self.hud_mode = HUDMode::Candidates {
                session,
                active_drawer: None,
                committed_once: false,
            };
            if let Some(notice) = self.interruption_notice.take() {
                self.candidate_warning = Some((notice, Instant::now()));
            }
            self.sync_pending_draft();
            if !in_sandbox {
                self.is_floating_panel_visible = true;
            }
            if let Some(base) = session_for_polish {
                self.start_candidate_polish(base, Duration::from_secs(12));
            }
        }
    }

    pub fn toggle_drawer(&mut self, drawer: HUDDrawer) {
        if let HUDMode::Candidates { ref mut active_drawer, .. } = self.hud_mode {
            if *active_drawer == Some(drawer) {
                *active_drawer = None;
            } else {
                *active_drawer = Some(drawer);
            }
        }
    }

    pub fn update_edited_text(&mut self, new_text: String) {
        if let HUDMode::Candidates { ref mut session, .. } = self.hud_mode {
            session.edited_text = new_text;
            session.has_manual_edits = true;
            session.diff_segments = TextDiff::diff(&session.raw_text, &session.edited_text);
            session.associations = self
                .pipeline
                .suggest_associations(&session.edited_text, session.is_private_app);
        }
    }

    pub fn switch_candidate_scene(&mut self, scene: SceneMode) {
        let HUDMode::Candidates { ref session, .. } = self.hud_mode else {
            return;
        };
        if session.scene == scene {
            return;
        }
        if session.has_manual_edits {
            self.candidate_warning = Some((
                ui_text("切换场景会覆盖手动编辑，请先复制或上屏"),
                Instant::now(),
            ));
            return;
        }
        let cloned = session.clone();
        let session_id = cloned.id;
        let req_id = Uuid::new_v4();
        self.active_request_id = req_id;
        let pipeline = Arc::clone(&self.pipeline);
        let tx = self.tx.clone();
        let repaint = Arc::clone(&self.repaint_ctx);
        let hwnd_shared = Arc::clone(&self.main_hwnd_shared);
        self.abort_active_task();
        self.active_task = Some(self.runtime.spawn(async move {
            let rebuilt = pipeline.rebuild_session(&cloned, scene).await;
            let _ = tx.send(AppMsg::SceneRebuilt {
                request_id: req_id,
                session_id,
                session: rebuilt,
            });
            if let Ok(g) = repaint.lock() {
                if let Some(c) = g.as_ref() {
                    c.request_repaint();
                }
            }
            wake_window_paint(hwnd_shared.load(Ordering::SeqCst));
        }));
    }

    pub fn toggle_edit(&mut self, edit_id: &str) {
        let HUDMode::Candidates { ref mut session, .. } = self.hud_mode else {
            return;
        };
        let baseline = ChineseFormatter::recompute_for_action(
            &session.raw_text,
            &session.edits,
            &self.settings,
            session.scene,
            session.action,
        );
        if let Some(item) = session.edits.iter_mut().find(|e| e.id == edit_id) {
            let new_applied = !item.applied;
            let kind = item.kind;
            let should_learn = new_applied && item.learnable_pair && !session.is_private_app && self.settings.auto_learn_corrections;
            let orig = item.original.clone();
            let repl = item.replacement.clone();
            item.applied = new_applied;
            let next = ChineseFormatter::recompute_for_action(
                &session.raw_text,
                &session.edits,
                &self.settings,
                session.scene,
                session.action,
            );
            if session.has_manual_edits || session.edited_text != baseline {
                match TextDiff::merging_toggle(&baseline, &session.edited_text, &next) {
                    Some(merged) => session.edited_text = merged,
                    None => {
                        if let Some(back) = session.edits.iter_mut().find(|e| e.id == edit_id) {
                            back.applied = !new_applied;
                        }
                        self.candidate_warning = Some((
                            ui_text("该处已手动编辑，为避免覆盖你的修改未切换此项。"),
                            Instant::now(),
                        ));
                        return;
                    }
                }
            } else {
                session.edited_text = next;
            }
            if kind == EditKind::LlmRewrite {
                if new_applied {
                    session.polish_rejected = false;
                    session.primary_style = CandidateStyle::AiPolished;
                    session.rewrite_engine_label =
                        self.settings.active_rewrite_preset().localized_short_title();
                } else {
                    session.polish_rejected = true;
                    session.primary_style = if session.edits.iter().any(|e| e.applied) {
                        CandidateStyle::Polished
                    } else {
                        CandidateStyle::Raw
                    };
                    session.rewrite_engine_label = ui_text("本地安全规则");
                }
            }
            session.diff_segments = TextDiff::diff(&session.raw_text, &session.edited_text);
            session.associations = self
                .pipeline
                .suggest_associations(&session.edited_text, session.is_private_app);
            if session.is_polishing && kind != EditKind::LlmRewrite {
                session.has_manual_edits = true;
            }
            if should_learn {
                self.learn_pair(&orig, &repl);
            }
        }
    }

    pub fn restore_raw_text(&mut self) {
        if let HUDMode::Candidates { ref mut session, .. } = self.hud_mode {
            for e in &mut session.edits {
                e.applied = false;
            }
            session.edited_text = session.raw_text.clone();
            session.has_manual_edits = false;
            session.polish_rejected = true;
            session.primary_style = CandidateStyle::Raw;
            session.rewrite_engine_label = ui_text("本地安全规则");
            session.diff_segments = TextDiff::diff(&session.raw_text, &session.edited_text);
        }
    }

    pub fn use_alternative_candidate(&mut self, item: &CandidateItem) {
        if let HUDMode::Candidates { ref mut session, .. } = self.hud_mode {
            session.edited_text = item.text.clone();
            session.primary_style = item.style;
            session.has_manual_edits = false;
            session.polish_rejected = item.style != CandidateStyle::AiPolished;
            if item.style == CandidateStyle::AiPolished {
                session.rewrite_engine_label =
                    self.settings.active_rewrite_preset().localized_short_title();
            } else {
                session.rewrite_engine_label = ui_text("本地安全规则");
                if item.style == CandidateStyle::Raw {
                    session.applied_replacements.clear();
                    for e in &mut session.edits {
                        e.applied = false;
                    }
                }
            }
            session.diff_segments = TextDiff::diff(&session.raw_text, &session.edited_text);
            session.associations = self
                .pipeline
                .suggest_associations(&session.edited_text, session.is_private_app);
        }
    }

    pub fn append_association_to_candidate(&mut self, item: &AssociationItem) {
        if let HUDMode::Candidates { ref mut session, .. } = self.hud_mode {
            session.edited_text = ChineseFormatter::apply_association(item, &session.edited_text);
            session.has_manual_edits = true;
            session.diff_segments = TextDiff::diff(&session.raw_text, &session.edited_text);
            session.associations = self
                .pipeline
                .suggest_associations(&session.edited_text, session.is_private_app);
        }
    }

    pub fn commit_current_result(&mut self) {
        let HUDMode::Candidates { ref session, ref mut committed_once, .. } = self.hud_mode else {
            return;
        };
        if *committed_once {
            return;
        }
        *committed_once = true;
        let cloned = session.clone();
        let text = cloned.edited_text.clone();
        let raw = cloned.raw_text.clone();
        let style = cloned.primary_style;
        let in_sandbox = self.recording_in_sandbox && cloned.target.is_none();
        self.perform_commit(cloned, text, raw, style, in_sandbox, true);
    }

    fn perform_commit(
        &mut self,
        session: CandidateSession,
        text: String,
        raw_text: String,
        style: CandidateStyle,
        in_sandbox: bool,
        is_manual: bool,
    ) {
        self.end_xasr_preview();
        if std::mem::take(&mut self.draft_interrupted) && !in_sandbox {
            self.hud_mode = HUDMode::Candidates {session, active_drawer: None, committed_once: false};
            self.candidate_warning = Some((ui_text("输入框已变化，请检查草稿后再上屏"), Instant::now()));
            self.is_floating_panel_visible = true;
            return;
        }
        if text.trim().is_empty() {
            if let HUDMode::Candidates { ref mut committed_once, .. } = self.hud_mode { *committed_once = false; }
            self.show_banner(ui_text("当前内容为空，已取消上屏"), false);
            return;
        }
        if !is_manual && self.settings.commit_style == CommitStyle::CandidateBar {
            self.hud_mode = HUDMode::Candidates {session, active_drawer: None, committed_once: false};
            self.sync_pending_draft();
            return;
        }
        if in_sandbox {
            let prev = self.sandbox_text.clone();
            self.sandbox_text = append_sandbox_text(&prev, &text);
            let committed_sandbox = self.sandbox_text.clone();
            self.update_sandbox_live_associations();
            self.record_commit_history(&session, &raw_text, &text, style);
            let hid = self.last_history_record_id;
            self.last_injection = Some(LastInjection {
                inserted_into_sandbox: true,
                previous_sandbox_text: Some(prev),
                committed_sandbox_text: Some(committed_sandbox),
                raw_text: raw_text.clone(),
                final_text: text.clone(),
                target: None,
                expected_after_caret: None,
                can_undo: true,
                may_observe_replacement: false,
                location: session.engine_location,
                history_record_id: hid,
            });
            self.hud_mode = HUDMode::Committed(CommittedToast {
                text,
                raw_text,
                inserted_into_sandbox: true,
                outcome_title: ui_text("已上屏"),
                outcome_note: ui_text("已填入试写结果"),
                is_clipboard_fallback: false,
                can_undo: true,
                polish_pending: false,
                late_polished_text: None,
                late_polish_label: None,
                history_record_id: hid,
                show_more: false,
                committed_at: Instant::now(),
            });
            self.sync_pending_draft();
            return;
        }

        let expected = self.locked_focus.clone();
        // The taskbar, desktop or our own windows being in front is not "the user moved to another
        // app": treat it as no foreground app so the original target gets reactivated.
        let current = TextInjector::capture_focus().filter(|f| !is_own_or_shell_window(f));
        let expected_target = expected.as_ref().map(|f| &f.target);
        let current_target = current.as_ref().map(|f| &f.target);
        let alive = expected
            .as_ref()
            .is_some_and(|f| TextInjector::is_process_alive(f.target.pid));

        let check_focus = !is_manual || self.settings.guard_focus_change;
        if check_focus {
            match FocusGuard::evaluate(
                expected_target,
                current_target,
                TextInjector::self_bundle_id(),
                alive,
                true,
            ) {
                InsertionDecision::ConfirmFocusSwitch { .. } => {
                    if let (Some(exp), Some(act)) = (expected.clone(), current.clone()) {
                        self.hud_mode = HUDMode::FocusMismatch(FocusMismatchPrompt {
                            text,
                            raw_text,
                            style,
                            session,
                            expected: exp,
                            actual: act,
                        });
                        self.is_floating_panel_visible = true;
                        return;
                    }
                }
                InsertionDecision::ReactivateTargetFirst(_) => {
                    if let Some(ref exp) = expected {
                        activate_and_wait_for_target(exp.hwnd);
                    }
                }
                InsertionDecision::CopyOnlyNoPermission | InsertionDecision::CopyOnlyTargetGone(_) => {
                    let note = ui_text("已复制到剪贴板，按 Ctrl+V 粘贴");
                    self.commit_to_clipboard(&session, text, raw_text, style, note);
                    return;
                }
                InsertionDecision::InsertNow(_) => {}
            }
        }

        let target_snap = expected.or(current);
        if cfg!(windows) && target_snap.is_none() {
            // Nothing but our own HUD or the shell is available: Ctrl+V would land in the HUD.
            let note = ui_text("已复制到剪贴板，按 Ctrl+V 粘贴");
            self.commit_to_clipboard(&session, text, raw_text, style, note);
            return;
        }
        let outcome = TextInjector::paste_text(&text, target_snap.as_ref(), self.settings.restore_clipboard, self.settings.terminal_paste);
        self.apply_injection_outcome(session, text, raw_text, style, outcome);
    }

    /// Copies `text`, records it in history and shows the "copied" toast. If the clipboard is
    /// unavailable nothing was delivered, so it reports the failure and keeps the text around.
    fn commit_to_clipboard(
        &mut self,
        session: &CandidateSession,
        text: String,
        raw_text: String,
        style: CandidateStyle,
        note: String,
    ) {
        self.last_injection = None;
        self.record_commit_history(session, &raw_text, &text, style);
        if !self.copy_text(&text) {
            self.show_clipboard_failure(session.engine_location, text);
            self.sync_pending_draft();
            return;
        }
        self.hud_mode = HUDMode::Committed(CommittedToast {
            text,
            raw_text,
            inserted_into_sandbox: false,
            outcome_title: ui_text("已复制"),
            outcome_note: note,
            is_clipboard_fallback: true,
            can_undo: false,
            polish_pending: false,
            late_polished_text: None,
            late_polish_label: None,
            history_record_id: self.last_history_record_id,
            show_more: false,
            committed_at: Instant::now(),
        });
        self.sync_pending_draft();
        if self.settings.show_floating_hud {
            self.is_floating_panel_visible = true;
        }
    }

    fn show_clipboard_failure(&mut self, location: EngineLocation, text: String) {
        self.hud_mode = HUDMode::Error(HUDErrorInfo {
            kind: HUDErrorKind::InjectionFailed,
            title: ui_text("未能自动粘贴"),
            message: ui_text("剪贴板写入失败，请重试"),
            location,
            can_retry_audio: false,
            can_retry_recording: false,
            can_open_mic_settings: false,
            can_recheck_engine: false,
            preserved_text: Some(text),
        });
        self.is_floating_panel_visible = true;
    }

    fn apply_injection_outcome(
        &mut self,
        session: CandidateSession,
        text: String,
        raw_text: String,
        style: CandidateStyle,
        outcome: InjectionOutcome,
    ) {
        match outcome {
            InjectionOutcome::PasteRequested {
                can_undo,
                expected_after_caret,
                target,
                ..
            } => {
                self.record_commit_history(&session, &raw_text, &text, style);
                let hid = self.last_history_record_id;
                let note = target.target.app_name.clone();
                // Corrections of a translation say nothing about what was heard.
                let may_observe_replacement = session.action.and_then(DictationAction::language).is_none()
                    && !session.is_private_app && !self.settings.is_private_app(&target.target.bundle_id);
                if may_observe_replacement {
                    self.watch_edits(&text, &raw_text, &target);
                }
                self.last_injection = Some(LastInjection {
                    inserted_into_sandbox: false,
                    previous_sandbox_text: None,
                    committed_sandbox_text: None,
                    raw_text: raw_text.clone(),
                    final_text: text.clone(),
                    target: Some(target),
                    expected_after_caret,
                    can_undo,
                    may_observe_replacement,
                    location: session.engine_location,
                    history_record_id: hid,
                });
                self.hud_mode = HUDMode::Committed(CommittedToast {
                    text,
                    raw_text,
                    inserted_into_sandbox: false,
                    outcome_title: ui_text("已请求粘贴"),
                    outcome_note: note,
                    is_clipboard_fallback: false,
                    can_undo,
                    polish_pending: false,
                    late_polished_text: None,
                    late_polish_label: None,
                    history_record_id: hid,
                    show_more: false,
                    committed_at: Instant::now(),
                });
                self.sync_pending_draft();
                if self.settings.show_floating_hud {
                    self.is_floating_panel_visible = true;
                }
            }
            InjectionOutcome::CopiedOnly(reason) => {
                self.last_injection = None;
                self.record_commit_history(&session, &raw_text, &text, style);
                self.hud_mode = HUDMode::Committed(CommittedToast {
                    text,
                    raw_text,
                    inserted_into_sandbox: false,
                    outcome_title: ui_text("已复制"),
                    outcome_note: if reason.is_empty() {
                        ui_text("已复制到剪贴板，按 Ctrl+V 粘贴")
                    } else {
                        reason
                    },
                    is_clipboard_fallback: true,
                    can_undo: false,
                    polish_pending: false,
                    late_polished_text: None,
                    late_polish_label: None,
                    history_record_id: self.last_history_record_id,
                    show_more: false,
                    committed_at: Instant::now(),
                });
                self.sync_pending_draft();
                if self.settings.show_floating_hud {
                    self.is_floating_panel_visible = true;
                }
            }
            InjectionOutcome::FocusMismatch => {
                self.last_injection = None;
                let actual = TextInjector::capture_focus().filter(|f| !is_own_or_shell_window(f));
                if let (Some(exp), Some(act)) = (self.locked_focus.clone(), actual) {
                    self.hud_mode = HUDMode::FocusMismatch(FocusMismatchPrompt {
                        text,
                        raw_text,
                        style,
                        session,
                        expected: exp,
                        actual: act,
                    });
                    self.sync_pending_draft();
                    self.is_floating_panel_visible = true;
                } else {
                    let note = ui_text("已复制到剪贴板，按 Ctrl+V 粘贴");
                    self.commit_to_clipboard(&session, text, raw_text, style, note);
                }
            }
            InjectionOutcome::ClipboardChanged => {
                self.last_injection = None;
                // The text is only on this card, so History is the way back to it.
                self.record_commit_history(&session, &raw_text, &text, style);
                self.hud_mode = HUDMode::Error(HUDErrorInfo {
                    kind: HUDErrorKind::InjectionFailed,
                    title: ui_text("未能自动粘贴"),
                    message: ui_text("焦点或剪贴板已变化，未发送粘贴，请确认后重试"),
                    location: session.engine_location,
                    can_retry_audio: false,
                    can_retry_recording: false,
                    can_open_mic_settings: false,
                    can_recheck_engine: false,
                    preserved_text: Some(text),
                });
                self.is_floating_panel_visible = true;
            }
            InjectionOutcome::PasswordField => {
                self.last_injection = None;
                if !self.copy_text(&text) {
                    self.show_clipboard_failure(session.engine_location, text);
                    return;
                }
                self.hud_mode = HUDMode::Error(HUDErrorInfo {
                    kind: HUDErrorKind::InjectionFailed,
                    title: ui_text("密码框保护"),
                    message: ui_text("当前为密码输入框，已暂停自动粘贴，文本已复制到剪贴板。"),
                    location: session.engine_location,
                    can_retry_audio: false,
                    can_retry_recording: false,
                    can_open_mic_settings: false,
                    can_recheck_engine: false,
                    preserved_text: Some(text),
                });
                self.is_floating_panel_visible = true;
            }
            InjectionOutcome::NoPermission(msg) | InjectionOutcome::Failed(msg) => {
                self.last_injection = None;
                self.record_commit_history(&session, &raw_text, &text, style);
                // `msg` tells the user the text is on the clipboard, so make sure that is true.
                if !self.copy_text(&text) {
                    self.show_clipboard_failure(session.engine_location, text);
                    return;
                }
                self.hud_mode = HUDMode::Error(HUDErrorInfo {
                    kind: HUDErrorKind::InjectionFailed,
                    title: ui_text("未能自动粘贴"),
                    message: msg,
                    location: session.engine_location,
                    can_retry_audio: false,
                    can_retry_recording: false,
                    can_open_mic_settings: false,
                    can_recheck_engine: false,
                    preserved_text: Some(text),
                });
                self.is_floating_panel_visible = true;
            }
        }
    }

    pub fn resolve_focus_mismatch(&mut self, resolution: FocusMismatchResolution) {
        if !matches!(self.hud_mode, HUDMode::FocusMismatch(_)) { return; }
        let HUDMode::FocusMismatch(prompt) = std::mem::replace(&mut self.hud_mode, HUDMode::Hidden) else {
            return;
        };
        match resolution {
            FocusMismatchResolution::CopyOnly => {
                let note = ui_text("已复制到剪贴板");
                self.commit_to_clipboard(&prompt.session, prompt.text, prompt.raw_text, prompt.style, note);
            }
            FocusMismatchResolution::InsertIntoActual => {
                let mut session = prompt.session;
                session.active_app_name = prompt.actual.target.app_name.clone();
                session.active_bundle_id = prompt.actual.target.bundle_id.clone();
                session.target = Some(prompt.actual.target.clone());
                if self.settings.is_private_app(&prompt.actual.target.bundle_id) {
                    session.is_private_app = true;
                }
                activate_and_wait_for_target(prompt.actual.hwnd);
                let outcome = TextInjector::paste_text(&prompt.text, Some(&prompt.actual), self.settings.restore_clipboard, self.settings.terminal_paste);
                if matches!(outcome, InjectionOutcome::FocusMismatch) {
                    // Never rewrite the focus-mismatch target to our own HUD if reactivation failed.
                    let fallback = if self.copy_text(&prompt.text) {
                        InjectionOutcome::CopiedOnly(ui_text("文本已保存到剪贴板，请按 ⌘V 粘贴。"))
                    } else {
                        InjectionOutcome::Failed(ui_text("剪贴板写入失败，请重试"))
                    };
                    self.apply_injection_outcome(session, prompt.text, prompt.raw_text, prompt.style, fallback);
                } else {
                    self.apply_injection_outcome(session, prompt.text, prompt.raw_text, prompt.style, outcome);
                }
            }
            FocusMismatchResolution::ReturnToExpected => {
                activate_and_wait_for_target(prompt.expected.hwnd);
                let outcome = TextInjector::paste_text(&prompt.text, Some(&prompt.expected), self.settings.restore_clipboard, self.settings.terminal_paste);
                if matches!(outcome, InjectionOutcome::FocusMismatch) {
                    let fallback = if self.copy_text(&prompt.text) {
                        InjectionOutcome::CopiedOnly(ui_text("文本已保存到剪贴板，请按 ⌘V 粘贴。"))
                    } else {
                        InjectionOutcome::Failed(ui_text("剪贴板写入失败，请重试"))
                    };
                    self.apply_injection_outcome(prompt.session, prompt.text, prompt.raw_text, prompt.style, fallback);
                } else {
                    self.apply_injection_outcome(prompt.session, prompt.text, prompt.raw_text, prompt.style, outcome);
                }
            }
        }
    }

    pub fn undo_last_commit(&mut self) {
        if let Some(ref last) = self.last_injection {
            if last.inserted_into_sandbox
                && last.committed_sandbox_text.as_deref() != Some(self.sandbox_text.as_str())
            {
                self.show_banner(ui_text("试写区已修改，未覆盖后续输入"), false);
                return;
            }
        }
        let Some(last) = self.last_injection.take() else {
            return;
        };
        if last.inserted_into_sandbox {
            if let Some(prev) = last.previous_sandbox_text {
                self.sandbox_text = prev;
                self.update_sandbox_live_associations();
            }
            self.dismiss_hud();
            return;
        }
        if last.can_undo {
            if let Some(ref target) = last.target {
                if TextInjector::undo_last(target, last.expected_after_caret).unwrap_or(false) {
                    self.forget_edits();
                }
            }
        }
        self.dismiss_hud();
    }

    fn update_history_record(&mut self, id: Uuid, final_text: &str, style: CandidateStyle) {
        if let Ok(mut guard) = self.store.lock() {
            guard.update_history(id, final_text, style);
        }
        self.sync_from_store();
    }

    pub fn revert_last_commit_to_raw(&mut self) {
        let toast_info = match &self.hud_mode {
            HUDMode::Committed(t) => Some((t.is_clipboard_fallback, t.raw_text.clone(), t.history_record_id)),
            _ => None,
        };
        if let Some((is_cb, raw, hid)) = toast_info {
            let matching_last = if is_cb {
                None
            } else {
                self.last_injection.clone().filter(|l| l.history_record_id == hid)
            };
            if let Some(last) = matching_last {
                self.replace_last_commit(last, &raw, CandidateStyle::Raw, &ui_text("已复制原文"));
            } else {
                let _ = self.copy_text(&raw);
                if let Some(id) = hid {
                    self.update_history_record(id, &raw, CandidateStyle::Raw);
                }
                self.show_banner(ui_text("已复制原文"), false);
            }
            return;
        }
        let Some(last) = self.last_injection.clone() else {
            return;
        };
        let replacement = last.raw_text.clone();
        self.replace_last_commit(last, &replacement, CandidateStyle::Raw, &ui_text("已复制原文"));
    }

    pub fn apply_late_polished_commit(&mut self) {
        let toast_info = match &self.hud_mode {
            HUDMode::Committed(t) => t
                .late_polished_text
                .clone()
                .map(|p| (t.is_clipboard_fallback, p, t.history_record_id)),
            _ => None,
        };
        let Some((is_cb, replacement, hid)) = toast_info else {
            return;
        };
        let matching_last = if is_cb {
            None
        } else {
            self.last_injection.clone().filter(|l| l.history_record_id == hid)
        };
        let Some(last) = matching_last else {
            let _ = self.copy_text(&replacement);
            if let Some(id) = hid {
                self.update_history_record(id, &replacement, CandidateStyle::AiPolished);
            }
            self.show_banner(ui_text("原窗口已变化，已复制润色版到剪贴板"), false);
            self.dismiss_hud();
            return;
        };
        self.replace_last_commit(
            last,
            &replacement,
            CandidateStyle::AiPolished,
            &ui_text("原窗口已变化，已复制润色版到剪贴板"),
        );
    }

    fn replace_last_commit(
        &mut self,
        last: LastInjection,
        replacement: &str,
        history_style: CandidateStyle,
        fallback_banner: &str,
    ) {
        if last.inserted_into_sandbox {
            if last.committed_sandbox_text.as_deref() != Some(self.sandbox_text.as_str()) {
                if history_style == CandidateStyle::AiPolished {
                    let _ = self.copy_text(replacement);
                    self.show_banner(ui_text("试写区已修改，未覆盖后续输入（已复制到剪贴板）"), false);
                } else {
                    self.show_banner(ui_text("试写区已修改，未覆盖后续输入"), false);
                }
                return;
            }
            self.abort_polish_task();
            let prev = last.previous_sandbox_text.as_deref().unwrap_or("");
            self.sandbox_text = append_sandbox_text(prev, replacement);
            self.update_sandbox_live_associations();
            if let Some(hid) = last.history_record_id {
                self.update_history_record(hid, replacement, history_style);
            }
            self.dismiss_hud();
            return;
        }
        self.abort_polish_task();
        if last.can_undo {
            if let Some(ref target) = last.target {
                if TextInjector::undo_last(target, last.expected_after_caret).unwrap_or(false) {
                    self.forget_edits();
                    std::thread::sleep(Duration::from_millis(50));
                    let outcome = TextInjector::paste_text(
                        replacement,
                        Some(target),
                        self.settings.restore_clipboard,
                        self.settings.terminal_paste,
                    );
                    if matches!(outcome, InjectionOutcome::PasteRequested { .. }) {
                        if last.may_observe_replacement {
                            self.watch_edits(replacement, &last.raw_text, target);
                        }
                        if let Some(hid) = last.history_record_id {
                            self.update_history_record(hid, replacement, history_style);
                        }
                        self.dismiss_hud();
                        return;
                    }
                    let _ = self.copy_text(replacement);
                    let detail = match outcome {
                        InjectionOutcome::Failed(msg)
                        | InjectionOutcome::NoPermission(msg)
                        | InjectionOutcome::CopiedOnly(msg)
                            if !msg.trim().is_empty() =>
                        {
                            msg
                        }
                        _ => ui_text("原窗口撤销后未能完成粘贴，已将文本复制到剪贴板，请手动 Ctrl+V。"),
                    };
                    self.hud_mode = HUDMode::Error(HUDErrorInfo {
                        kind: HUDErrorKind::InjectionFailed,
                        title: ui_text("替换粘贴失败，已复制"),
                        message: detail,
                        location: last.location,
                        can_retry_audio: false,
                        can_retry_recording: false,
                        can_open_mic_settings: false,
                        can_recheck_engine: false,
                        preserved_text: Some(replacement.to_string()),
                    });
                    self.is_floating_panel_visible = true;
                    return;
                }
            }
        }
        let _ = self.copy_text(replacement);
        self.show_banner(fallback_banner.to_string(), false);
        self.hud_mode = HUDMode::Error(HUDErrorInfo {
            kind: HUDErrorKind::InjectionFailed,
            title: ui_text("替换粘贴失败，已复制"),
            message: fallback_banner.to_string(),
            location: last.location,
            can_retry_audio: false,
            can_retry_recording: false,
            can_open_mic_settings: false,
            can_recheck_engine: false,
            preserved_text: Some(replacement.to_string()),
        });
        self.is_floating_panel_visible = true;
    }

    pub fn abort_active_task(&mut self) {
        if let Some(handle) = self.active_task.take() {
            handle.abort();
        }
    }

    pub fn abort_polish_task(&mut self) {
        if let Some(handle) = self.polish_task.take() {
            handle.abort();
        }
        self.polish_request_id = Uuid::new_v4();
    }

    pub fn preserve_pending_direct_polish(&mut self) {
        let Some((session, _in_sandbox)) = self.pending_direct_polish.take() else {
            return;
        };
        self.direct_polish_committed = true;
        self.abort_polish_task();
        if session.edited_text.trim().is_empty() {
            return;
        }
        let text = session.edited_text.clone();
        let raw = session.raw_text.clone();
        let style = session.primary_style;
        self.record_commit_history(&session, &raw, &text, style);
        let _ = self.copy_text(&text);
        self.show_banner(ui_text("上一段听写已保存到历史与剪贴板"), false);
    }

    pub fn can_cancel_dictation(&self) -> bool {
        !self.capturing_hotkey && matches!(self.hud_mode, HUDMode::Recording { .. } | HUDMode::Transcribing { .. })
    }

    pub fn sync_cancel_key(&mut self) {
        let binding = self.can_cancel_dictation()
            .then(|| (self.active_request_id, self.settings.active_cancel_hotkey()));
        if binding != self.armed_cancel {
            self.armed_cancel = binding;
            if let Some(manager) = &self.hotkey_manager { manager.set_cancel(binding); }
        }
    }

    pub fn cancel_dictation_by_key(&mut self) {
        if !self.can_cancel_dictation() { return; }
        // Unlike "skip polish", cancelling the entire dictation must never type the fallback.
        self.pending_direct_polish = None;
        self.cancel_transcription();
        self.sync_cancel_key();
    }

    pub fn cancel_transcription(&mut self) {
        if self.close_notice().is_some() {
            return;
        }
        if let HUDMode::Transcribing { location, is_polishing: false, .. } = self.hud_mode {
            if let Some((path, duration_ms, in_sandbox, dest)) = self.active_transcription_audio.take() {
                let was_owned = self.in_flight_owned_audio.remove(&path);
                if was_owned && path.exists() {
                    self.active_request_id = Uuid::new_v4();
                    self.abort_active_task();
                    self.abort_polish_task();
                    self.preserved_audio_path = Some(path);
                    self.preserved_audio_duration_ms = duration_ms;
                    self.preserved_audio_sandbox = in_sandbox;
                    self.preserved_audio_delete_on_success = true;
                    self.preserved_audio_destination = Some(dest);
                    self.hud_mode = HUDMode::Error(HUDErrorInfo {
                        kind: HUDErrorKind::Generic,
                        title: ui_text("已取消识别"),
                        message: ui_text("已取消识别，录音已暂存，可点击「重试识别」重新转写。"),
                        location,
                        can_retry_audio: true,
                        can_retry_recording: true,
                        can_open_mic_settings: false,
                        can_recheck_engine: false,
                        preserved_text: None,
                    });
                    if !in_sandbox && self.settings.show_floating_hud {
                        self.is_floating_panel_visible = true;
                    }
                    self.sync_pending_draft();
                    return;
                }
            }
        }
        self.dismiss_hud();
    }

    pub fn dismiss_hud(&mut self) {
        self.window_context.cancel();
        self.end_xasr_preview();
        if let Some((session, in_sandbox)) = self.pending_direct_polish.take() {
            self.direct_polish_committed = true;
            self.abort_polish_task();
            let reason = session.action.map_or_else(|| ui_text("已取消润色"), |a| action_text(a, "已取消翻译", "已取消润色"));
            self.last_polish_failed = false;
            self.insert_unpolished(session, in_sandbox, showing_original(&reason));
            self.last_polish_status = Some(reason);
            return;
        }
        if self.recorder.is_recording() {
            self.recorder.cancel();
            self.update_tray_labels();
        }
        self.active_request_id = Uuid::new_v4();
        self.active_transcription_audio = None;
        self.abort_active_task();
        self.abort_polish_task();
        self.recording_commit_style = None;
        self.clear_preserved_audio();
        self.hud_mode = HUDMode::Hidden;
        self.is_floating_panel_visible = false;
        self.candidate_warning = None;
        self.sync_pending_draft();
    }

    /// Falls back to the local version. After a feature shortcut the original is shown but never typed by itself.
    fn insert_unpolished(&mut self, session: CandidateSession, in_sandbox: bool, warning: String) {
        if session.action.is_none() {
            let (text, raw, style) = (session.edited_text.clone(), session.raw_text.clone(), session.primary_style);
            self.perform_commit(session, text, raw, style, in_sandbox, false);
            return;
        }
        self.recording_commit_style = None;
        self.hud_mode = HUDMode::Candidates { session, active_drawer: None, committed_once: false };
        self.candidate_warning = Some((warning, Instant::now()));
        self.sync_pending_draft();
        if !in_sandbox { self.is_floating_panel_visible = true; }
    }

    /// Mirrors uncommitted non-private external HUD drafts (`Candidates` / `FocusMismatch`) onto
    /// disk so an unexpected UI panic never discards the user's transcript.
    pub fn sync_pending_draft(&mut self) {
        if self.preview.is_some() {
            return;
        }
        let desired = match &self.hud_mode {
            HUDMode::Candidates { session, .. }
                if !(self.recording_in_sandbox && session.target.is_none())
                    && !session.is_private_app
                    && !session.edited_text.trim().is_empty() =>
            {
                Some(PendingDraft {
                    text: session.edited_text.clone(),
                    raw_text: session.raw_text.clone(),
                    active_app_name: session.active_app_name.clone(),
                    scene: session.scene,
                    style: session.primary_style,
                    asr_engine_label: session.asr_engine_label.clone(),
                    engine_location: session.engine_location,
                    asr_latency_ms: session.asr_latency_ms,
                })
            }
            HUDMode::FocusMismatch(prompt)
                if !(self.recording_in_sandbox && prompt.session.target.is_none())
                    && !prompt.session.is_private_app
                    && !prompt.text.trim().is_empty() =>
            {
                Some(PendingDraft {
                    text: prompt.text.clone(),
                    raw_text: prompt.raw_text.clone(),
                    active_app_name: prompt.session.active_app_name.clone(),
                    scene: prompt.session.scene,
                    style: prompt.style,
                    asr_engine_label: prompt.session.asr_engine_label.clone(),
                    engine_location: prompt.session.engine_location,
                    asr_latency_ms: prompt.session.asr_latency_ms,
                })
            }
            HUDMode::Transcribing { is_polishing: true, .. } => {
                self.pending_direct_polish.as_ref().and_then(|(session, in_sandbox)| {
                    if (*in_sandbox && session.target.is_none())
                        || session.is_private_app
                        || session.edited_text.trim().is_empty()
                    {
                        None
                    } else {
                        Some(PendingDraft {
                            text: session.edited_text.clone(),
                            raw_text: session.raw_text.clone(),
                            active_app_name: session.active_app_name.clone(),
                            scene: session.scene,
                            style: session.primary_style,
                            asr_engine_label: session.asr_engine_label.clone(),
                            engine_location: session.engine_location,
                            asr_latency_ms: session.asr_latency_ms,
                        })
                    }
                })
            }
            _ => None,
        };
        if desired == self.last_saved_draft {
            return;
        }
        if desired.is_some()
            && self
                .last_draft_save_failed_at
                .is_some_and(|at| at.elapsed() < Duration::from_secs(5))
        {
            return;
        }
        if let Ok(guard) = self.store.lock() {
            match &desired {
                Some(draft) => {
                    if guard.save_pending_draft(draft) {
                        self.last_saved_draft = desired;
                        self.last_draft_save_failed_at = None;
                    } else {
                        self.last_draft_save_failed_at = Some(Instant::now());
                    }
                }
                None => {
                    guard.clear_pending_draft();
                    self.last_saved_draft = None;
                    self.last_draft_save_failed_at = None;
                }
            }
        }
    }

    fn recover_pending_draft(&mut self) {
        let draft = self.store.lock().ok().and_then(|g| g.load_pending_draft());
        let Some(draft) = draft else {
            return;
        };
        let rec = HistoryRecord {
            revised_text: None,
            id: Uuid::new_v4(),
            timestamp: Utc::now(),
            active_app_name: draft.active_app_name.clone(),
            scene: draft.scene,
            raw_text: draft.raw_text.clone(),
            final_text: draft.text.clone(),
            selected_style: draft.style,
            asr_engine_label: draft.asr_engine_label.clone(),
            engine_location: draft.engine_location,
            asr_latency_ms: draft.asr_latency_ms,
            applied_replacements: Vec::new(),
            applied_edits: Vec::new(),
        };
        if let Ok(mut guard) = self.store.lock() {
            guard.append_history(rec);
            guard.clear_pending_draft();
        }
        self.sync_from_store();
        self.sandbox_raw_input = draft.raw_text;
        self.sandbox_text = draft.text;
        self.update_sandbox_live_associations();
        self.sandbox_initialized = true;
        self.show_banner(
            ui_text("已恢复上次中断前未上屏的听写内容，已保存到历史记录与试写区"),
            false,
        );
    }

    fn history_record(session: &CandidateSession, raw_text: &str, final_text: &str, style: CandidateStyle) -> HistoryRecord {
        HistoryRecord {
            revised_text: None,
            id: Uuid::new_v4(),
            timestamp: Utc::now(),
            active_app_name: session.active_app_name.clone(),
            scene: session.scene,
            raw_text: raw_text.to_string(),
            final_text: final_text.to_string(),
            selected_style: style,
            asr_engine_label: session.asr_engine_label.clone(),
            engine_location: session.engine_location,
            asr_latency_ms: session.asr_latency_ms,
            applied_replacements: session.applied_replacements.clone(),
            applied_edits: session.edits.iter().filter(|e| e.applied).cloned().collect(),
        }
    }

    fn record_commit_history(
        &mut self,
        session: &CandidateSession,
        raw_text: &str,
        final_text: &str,
        style: CandidateStyle,
    ) {
        if session.is_private_app || self.settings.is_private_app(&session.active_bundle_id) || final_text.trim().is_empty() {
            self.last_history_record_id = None;
            return;
        }
        let rec = Self::history_record(session, raw_text, final_text, style);
        let rec_id = rec.id;
        if let Ok(mut guard) = self.store.lock() {
            guard.record_usage(final_text);
            guard.append_history(rec);
        }
        self.last_history_record_id = Some(rec_id);
        self.sync_from_store();
    }

    pub fn update_sandbox_live_associations(&mut self) {
        self.sandbox_live_associations = self.pipeline.suggest_associations(&self.sandbox_text, false);
    }

    pub fn apply_sandbox_live_association(&mut self, item: &AssociationItem) {
        self.sandbox_text = ChineseFormatter::apply_association(item, &self.sandbox_text);
        self.update_sandbox_live_associations();
    }

    pub fn copy_text(&mut self, text: &str) -> bool {
        match TextInjector::copy_to_clipboard(text) {
            Ok(()) => true,
            Err(_) => false,
        }
    }

    pub fn copy_history_item(&mut self, id: Uuid, text: &str) {
        if self.copy_text(text) {
            self.copied_history_id = Some((id, Instant::now()));
        } else {
            self.show_banner(ui_text("剪贴板写入失败，请重试"), false);
        }
    }

    // MARK: - Lexicon & Associations & History CRUD

    pub(crate) fn push_undo_entries(&mut self, label: impl Into<String>) {
        self.push_undo(|store| store.snapshot_entries(label));
    }

    fn push_undo(&mut self, snapshot: impl FnOnce(&LexiconStore) -> StoreSnapshot) {
        if let Ok(guard) = self.store.lock() {
            let snap = snapshot(&guard);
            self.lexicon_undo_stack.push(snap);
            if self.lexicon_undo_stack.len() > MAX_UNDO_STEPS {
                self.lexicon_undo_stack.remove(0);
            }
        }
    }

    pub fn latest_undo_label(&self) -> Option<&str> {
        self.lexicon_undo_stack.last().map(|s| match s {
            StoreSnapshot::Entries { label, .. } => label.as_str(),
            StoreSnapshot::Associations { label, .. } => label.as_str(),
        })
    }

    pub fn undo_lexicon_action(&mut self) {
        let Some(snap) = self.lexicon_undo_stack.pop() else {
            return;
        };
        let label = undo_label_text(match &snap {
            StoreSnapshot::Entries { label, .. } | StoreSnapshot::Associations { label, .. } => label,
        });
        let error = {
            let Ok(mut guard) = self.store.lock() else { self.lexicon_undo_stack.push(snap); return };
            if guard.restore_snapshot(snap.clone()) { None } else { guard.last_persistence_error.clone() }
        };
        if let Some(error) = error {
            self.lexicon_undo_stack.push(snap);
            self.show_banner(error, false);
            return;
        }
        self.sync_from_store();
        self.refresh_doubts();
        self.show_banner(ui_text_fmt("已撤销：{0}", &[&label]), false);
    }

    pub fn toggle_lexicon_fold(&mut self, fold: LexiconFold) {
        if !self.lexicon_open.remove(&fold) {
            self.lexicon_open.insert(fold);
        }
    }

    pub fn save_entry(&mut self, entry: LexiconEntry) {
        let term = entry.term.clone();
        self.lexicon_open.insert(LexiconFold::Words(entry.category));
        self.push_undo_entries(ui_text_fmt("保存「{0}」", &[&term]));
        if let Ok(mut guard) = self.store.lock() {
            guard.upsert_entry(entry);
        }
        self.sync_from_store();
        self.show_banner(ui_text_fmt("已保存词条「{0}」", &[&term]), true);
    }

    pub fn delete_entry(&mut self, id: Uuid) {
        let term = self
            .entries
            .iter()
            .find(|e| e.id == id)
            .map(|e| e.term.clone())
            .unwrap_or_default();
        self.push_undo_entries(ui_text_fmt("删除「{0}」", &[&term]));
        if let Ok(mut guard) = self.store.lock() {
            guard.delete_entry(id);
        }
        self.sync_from_store();
        if self.selected_lexicon_id == Some(id) {
            self.selected_lexicon_id = None;
        }
        self.show_banner(ui_text_fmt("已删除「{0}」", &[&term]), true);
    }

    pub fn toggle_entry_enabled(&mut self, id: Uuid) {
        self.push_undo_entries(ui_text("切换启用状态"));
        if let Ok(mut guard) = self.store.lock() {
            guard.toggle_entry_enabled(id);
        }
        self.sync_from_store();
    }

    pub fn toggle_entry_pinned(&mut self, id: Uuid) {
        self.push_undo_entries(ui_text("切换置顶状态"));
        if let Ok(mut guard) = self.store.lock() {
            guard.toggle_entry_pinned(id);
        }
        self.sync_from_store();
    }

    pub fn learn_pair(&mut self, wrong: &str, right: &str) {
        self.push_undo_entries(ui_text_fmt("已记住：{0} → {1}", &[wrong, right]));
        if let Ok(mut guard) = self.store.lock() {
            guard.learn_correction(wrong, right, LexiconCategory::Custom);
        }
        self.sync_from_store();
        self.show_banner(ui_text_fmt("已记住：{0} → {1}", &[wrong, right]), false);
    }

    pub fn apply_import_preview(&mut self, preview: &ImportPreviewResult, skip_conflicts: bool, merge_existing: bool) {
        self.push_undo_entries(ui_text("批量导入词库"));
        let res = if let Ok(mut guard) = self.store.lock() {
            guard.apply_import_preview(preview, skip_conflicts, merge_existing)
        } else {
            return;
        };
        self.sync_from_store();
        let added = res.added.to_string();
        let merged = res.merged.to_string();
        self.show_banner(
            ui_text_fmt("已导入：新增 {0} 条，合并 {1} 条", &[&added, &merged]),
            true,
        );
    }

    pub fn save_association(&mut self, rule: AssociationRule) {
        if let Ok(mut guard) = self.store.lock() {
            guard.upsert_association(rule);
        }
        self.sync_from_store();
    }

    pub fn delete_association(&mut self, id: Uuid) {
        let Some(trigger) = self.associations.iter().find(|r| r.id == id).map(|r| r.trigger.clone()) else {
            return;
        };
        self.push_undo(|store| store.snapshot_associations(ui_text_fmt("删除联想「{0}」", &[&trigger])));
        if let Ok(mut guard) = self.store.lock() {
            guard.delete_association(id);
        }
        self.sync_from_store();
        self.show_banner(ui_text_fmt("已删除联想「{0}」（可撤销）", &[&trigger]), true);
    }

    pub fn toggle_association_enabled(&mut self, id: Uuid) {
        if let Ok(mut guard) = self.store.lock() {
            guard.toggle_association_enabled(id);
        }
        self.sync_from_store();
    }

    pub fn delete_history_item(&mut self, id: Uuid) {
        if let Ok(mut guard) = self.store.lock() {
            guard.history.retain(|h| h.id != id);
            guard.save_history();
        }
        self.sync_from_store();
    }

    pub fn revise_history(&mut self, id: Uuid, text: &str, selected: &[qingyu_core::history::Correction]) {
        let result = self.store.lock().ok().and_then(|mut store| {
            let old = store.snapshot_entries(HISTORY_UNDO);
            store.revise_history(id, text, selected).map(|n| (n, old, store.last_persistence_error.clone()))
        });
        let Some((n, old, error)) = result else {
            self.show_banner(ui_text("未能保存修订"), false);
            return;
        };
        if n > 0 {
            self.lexicon_undo_stack.push(old);
            if self.lexicon_undo_stack.len() > MAX_UNDO_STEPS { self.lexicon_undo_stack.remove(0); }
        }
        self.history_draft = None;
        self.sync_from_store();
        self.update_sandbox_live_associations();
        let message = if n < selected.len() { "修订已保存，重复或冲突项未学习" }
            else if n > 0 { "修订已保存并记入词库" } else { "修订已保存，词库未变" };
        self.show_banner(error.unwrap_or_else(||ui_text(message)), false);
    }

    pub fn clear_history(&mut self) {
        self.history_draft = None;
        if let Ok(mut guard) = self.store.lock() {
            guard.clear_history();
        }
        self.history_confirm_clear = false;
        self.sync_from_store();
        self.show_banner(ui_text("已清空历史记录"), false);
    }

    // MARK: - Engines & Credentials

    /// The speech service shown on the right of the engines page.
    pub fn viewed_asr(&self) -> ASREngineMode {
        self.engines_ui.viewed_asr.unwrap_or(self.settings.asr_mode)
    }

    /// Shows a speech service without switching to it.
    pub fn view_asr(&mut self, mode: ASREngineMode) {
        if self.viewed_asr() != mode {
            self.clear_engine_drafts();
            self.engine_show_advanced = false;
        }
        self.engines_ui.viewed_asr = Some(mode);
        self.refresh_secret_presence(mode);
    }

    pub fn viewed_rewrite_preset_id(&self) -> String {
        self.engines_ui
            .viewed_preset
            .clone()
            .unwrap_or_else(|| self.settings.rewrite_preset_id.clone())
    }

    /// Shows an AI polish model without switching to it. `None` goes back to the one in use.
    pub fn view_rewrite_preset(&mut self, preset_id: Option<&str>) {
        let next = preset_id.unwrap_or(&self.settings.rewrite_preset_id).to_string();
        if self.viewed_rewrite_preset_id() != next {
            self.llm_key_draft.clear();
            self.rewrite_show_advanced = false;
        }
        self.engines_ui.viewed_preset = preset_id.map(str::to_string);
        self.refresh_llm_secret_presence(&next);
    }

    pub fn select_asr_provider(&mut self, mode: ASREngineMode) {
        self.engines_ui.viewed_asr = None;
        if self.settings.asr_mode == mode {
            return;
        }
        self.settings.asr_mode = mode;
        self.clear_engine_drafts();
        self.engine_show_advanced = false;
        self.persist_settings();
        if mode.is_cloud() {
            self.refresh_secret_presence(mode);
        }
        if self.system_hooks_enabled || mode.is_cloud() {
            self.refresh_engine_health();
        }
    }

    pub fn select_quick_engine(&mut self, mode: ASREngineMode) -> bool {
        self.select_asr_provider(mode);
        let needs_setup = mode.is_cloud() && !self.is_provider_quick_ready(mode);
        if needs_setup {
            self.engines_ui.page = EnginesPage::Speech;
        }
        needs_setup
    }

    pub fn update_cloud_config(&mut self, mode: ASREngineMode, mutate: impl FnOnce(&mut CloudASRConfig)) {
        let mut cfg = self.settings.cloud_config(mode);
        let prev_endpoint = cfg.endpoint.clone();
        let prev_cred = cfg.credential_mode;
        let prev_auth = cfg.volc_auth_mode;
        mutate(&mut cfg);
        if has_query_or_userinfo(&cfg.endpoint) {
            self.show_banner(ui_text("接口地址不能包含查询参数、账号或密钥，请使用单独的密钥输入框"), false);
            return;
        }
        self.settings.set_cloud_config(mode, cfg.clone());
        if cfg.endpoint != prev_endpoint || cfg.credential_mode != prev_cred || cfg.volc_auth_mode != prev_auth {
            self.clear_engine_drafts();
        }
        self.persist_settings();
        self.refresh_secret_presence(mode);
    }

    pub fn reset_cloud_config(&mut self, mode: ASREngineMode) {
        let def = mode.default_config();
        self.settings.set_cloud_config(mode, def);
        self.clear_engine_drafts();
        self.persist_settings();
        self.refresh_secret_presence(mode);
        self.refresh_engine_health();
        self.show_banner(ui_text("已恢复默认参数"), false);
    }

    pub fn set_upload_consent(&mut self, allowed: bool, mode: ASREngineMode) {
        let ep = self.settings.cloud_config(mode).endpoint;
        if allowed && !mode.accepts_endpoint(&ep) {
            self.show_banner(ui_text("请先检查接口地址或恢复默认参数"), false);
            return;
        }
        self.settings.set_upload_consent(mode, allowed);
        self.persist_settings();
        self.refresh_engine_health();
    }

    pub fn upload_recipient(&self, mode: ASREngineMode) -> String {
        if mode != ASREngineMode::OpenAICompatibleCloud && mode != ASREngineMode::AliyunQwen {
            return mode.short_title();
        }
        let ep = self.settings.cloud_config(mode).endpoint;
        if !mode.accepts_endpoint(&ep) {
            return ui_text("无效接口");
        }
        match extract_host(&ep) {
            Some(host) => format!("{} · {}", mode.short_title(), host),
            None => ui_text("无效接口"),
        }
    }

    pub fn has_configured_secret(&self, mode: ASREngineMode, slot: SecretSlot) -> bool {
        if !mode.is_cloud() {
            return false;
        }
        let cfg = self.settings.cloud_config(mode);
        if !self.settings.credential_matches_endpoint(mode, &cfg) {
            return false;
        }
        match cfg.credential_mode {
            CredentialStorageMode::Environment => {
                let var = match slot {
                    SecretSlot::Primary => cfg.api_key_env_var.trim(),
                    SecretSlot::Secondary => cfg.secondary_key_env_var.trim(),
                };
                !var.is_empty() && std::env::var(var).ok().is_some_and(|v| !v.trim().is_empty())
            }
            CredentialStorageMode::SessionOnly => {
                self.pipeline.session_store().has(mode, slot.is_secondary())
            }
            CredentialStorageMode::Keychain => {
                *self.secret_presence_cache.get(&(mode, slot)).unwrap_or(&false)
            }
        }
    }

    pub fn refresh_secret_presence(&mut self, mode: ASREngineMode) {
        if !mode.is_cloud() {
            return;
        }
        let cfg = self.settings.cloud_config(mode);
        if cfg.credential_mode != CredentialStorageMode::Keychain {
            return;
        }
        let has_p = self.persistent_secrets_available && self.secret_store.has(mode, false);
        let has_s = self.persistent_secrets_available && self.secret_store.has(mode, true);
        self.secret_presence_cache.insert((mode, SecretSlot::Primary), has_p);
        self.secret_presence_cache.insert((mode, SecretSlot::Secondary), has_s);
    }

    pub fn refresh_all_cloud_secret_presence(&mut self) {
        for mode in ASREngineMode::CLOUD_PROVIDERS {
            self.refresh_secret_presence(mode);
        }
    }

    // MARK: - AI Polish Presets, Secrets & Workflow (Issue #11)

    fn record_polish_success(&mut self, res: &RewriteResult) {
        self.last_polish_failed = false;
        self.last_polish_status = Some(format!(
            "{} · {:.1}s",
            res.engine_label,
            res.latency_ms as f64 / 1000.0
        ));
    }

    fn record_polish_failure(&mut self, err: &RewriteError) {
        self.rewrite_test_outcome = None;
        self.last_polish_failed = true;
        let short = err.short_label();
        self.last_polish_status = Some(ui_text_fmt("上次{0}", &[&short]));
    }

    fn wake_ui(&self) {
        if let Ok(g) = self.repaint_ctx.lock() {
            if let Some(c) = g.as_ref() {
                c.request_repaint();
            }
        }
        wake_window_paint(self.main_hwnd_shared.load(Ordering::SeqCst));
    }

    pub fn has_configured_llm_secret(&self, preset_id: &str) -> bool {
        let cfg = self.settings.rewrite_config(Some(preset_id));
        match cfg.credential_mode {
            CredentialStorageMode::Environment => {
                let var = cfg.api_key_env_var.trim();
                !var.is_empty() && std::env::var(var).ok().is_some_and(|v| !v.trim().is_empty())
            }
            CredentialStorageMode::SessionOnly => self.pipeline.session_store().has_llm(&cfg.account(preset_id)),
            CredentialStorageMode::Keychain => *self
                .llm_secret_presence_cache
                .get(&cfg.account(preset_id))
                .unwrap_or(&false),
        }
    }

    pub fn refresh_llm_secret_presence(&mut self, preset_id: &str) {
        let cfg = self.settings.rewrite_config(Some(preset_id));
        if cfg.credential_mode != CredentialStorageMode::Keychain {
            return;
        }
        let has = self.persistent_secrets_available && self.secret_store.has_llm(&cfg.account(preset_id));
        self.llm_secret_presence_cache
            .insert(cfg.account(preset_id), has);
    }

    pub fn refresh_all_llm_secret_presence(&mut self) {
        self.refresh_all_cloud_secret_presence();
        for preset in &RewritePresetCatalog::shared().presets {
            if !preset.is_local {
                let has = self.persistent_secrets_available && self.secret_store.has_llm(&self.settings.rewrite_config(Some(&preset.id)).account(&preset.id));
                self.llm_secret_presence_cache
                    .insert(self.settings.rewrite_config(Some(&preset.id)).account(&preset.id), has);
            }
        }
    }

    pub fn save_llm_secret(&mut self, value: &str, preset_id: &str) -> bool {
        let trimmed = value.trim();
        if trimmed.is_empty() {
            return false;
        }
        let cfg = self.settings.rewrite_config(Some(preset_id));
        let res = match cfg.credential_mode {
            CredentialStorageMode::Keychain => {
                if !self.persistent_secrets_available {
                    Err(ui_text(
                        "当前环境无法使用系统凭据管理器，请切换为「仅本次生效」或「环境变量」。",
                    ))
                } else {
                    self.secret_store.set_llm(&cfg.account(preset_id), trimmed)
                }
            }
            CredentialStorageMode::SessionOnly => {
                self.pipeline.session_store().set_llm(&cfg.account(preset_id), trimmed)
            }
            CredentialStorageMode::Environment => return false,
        };
        match res {
            Ok(()) => {
                self.forget_rewrite_test(preset_id);
                if cfg.credential_mode == CredentialStorageMode::Keychain {
                    self.llm_secret_presence_cache
                        .insert(cfg.account(preset_id), true);
                }
                let title = RewritePresetCatalog::shared()
                    .preset(preset_id)
                    .localized_short_title();
                self.show_banner(ui_text_fmt("已保存「{0}」润色密钥", &[&title]), false);
                true
            }
            Err(err) => {
                self.show_banner(err, false);
                false
            }
        }
    }

    /// A test only vouches for the key it was made with.
    fn forget_rewrite_test(&mut self, preset_id: &str) {
        if self.settings.rewrite_preset_id == preset_id {
            self.rewrite_test_outcome = None;
            self.last_polish_status = None;
            self.last_polish_failed = false;
        }
    }

    pub fn clear_llm_secret(&mut self, preset_id: &str) {
        self.forget_rewrite_test(preset_id);
        let cfg = self.settings.rewrite_config(Some(preset_id));
        match cfg.credential_mode {
            CredentialStorageMode::Keychain => {
                if self.persistent_secrets_available {
                    let _ = self.secret_store.delete_llm(&cfg.account(preset_id));
                }
                self.llm_secret_presence_cache
                    .insert(cfg.account(preset_id), false);
            }
            CredentialStorageMode::SessionOnly => {
                let _ = self.pipeline.session_store().delete_llm(&cfg.account(preset_id));
            }
            CredentialStorageMode::Environment => {}
        }
        let title = RewritePresetCatalog::shared()
            .preset(preset_id)
            .localized_short_title();
        self.show_banner(ui_text_fmt("已清除「{0}」润色密钥", &[&title]), false);
    }

    pub fn select_rewrite_preset(&mut self, preset_id: &str) {
        if let Some(handle) = self.rewrite_test_task.take() {
            handle.abort();
        }
        if let Some(handle) = self.local_llm_probe_task.take() {
            handle.abort();
        }
        self.rewrite_test_request_id = Uuid::new_v4();
        self.local_llm_probe_request_id = Uuid::new_v4();
        self.is_testing_rewrite = false;
        self.is_probing_local_llm = false;
        self.settings.select_rewrite_preset(preset_id);
        self.llm_key_draft.clear();
        self.rewrite_test_outcome = None;
        self.local_llm_probe_result = None;
        self.last_polish_status = None;
        self.last_polish_failed = false;
        self.refresh_llm_secret_presence(preset_id);
        self.persist_settings();
    }

    pub fn update_rewrite_config(
        &mut self,
        preset_id: &str,
        mutate: impl FnOnce(&mut RewriteProviderConfig),
    ) {
        let old = self.settings.rewrite_config(Some(preset_id));
        let mut cfg = old.clone();
        mutate(&mut cfg);
        if cfg.endpoint.contains(['?', '#', '@']) {
            self.show_banner(ui_text("请勿在接口地址中填写查询参数、账号或密钥"), false);
            return;
        }
        self.settings.set_rewrite_config(cfg.clone(), Some(preset_id));
        if cfg.endpoint != old.endpoint {
            if self.viewed_rewrite_preset_id() == preset_id {
                self.llm_key_draft.clear();
            }
            self.refresh_llm_secret_presence(preset_id);
        }
        if cfg != old && self.settings.rewrite_preset_id == preset_id {
            if let Some(handle) = self.rewrite_test_task.take() {
                handle.abort();
            }
            self.rewrite_test_request_id = Uuid::new_v4();
            self.is_testing_rewrite = false;
            self.rewrite_test_outcome = None;
            self.last_polish_status = None;
            self.last_polish_failed = false;
        }
        self.persist_settings();
    }

    pub fn is_rewrite_configured_cached(
        &self,
        preset_id: Option<&str>,
        config_override: Option<&RewriteProviderConfig>,
    ) -> bool {
        let id = preset_id.unwrap_or(&self.settings.rewrite_preset_id);
        let preset = RewritePresetCatalog::shared().preset(id);
        let owned;
        let cfg = match config_override {
            Some(c) => c,
            None => {
                owned = self.settings.rewrite_config(Some(id));
                &owned
            }
        };
        let ep = self.settings.effective_rewrite_endpoint(Some(id), Some(cfg));
        let model = cfg.model.trim();
        if ep.trim().is_empty() || model.is_empty() {
            return false;
        }
        let Some(url) = EngineEndpoint::parse_allowed(ep.trim()) else {
            return false;
        };
        if EngineEndpoint::loopback(&url) {
            return true;
        }
        if cfg.reuse_asr_key && self.settings.can_reuse_speech_key(Some(id), Some(cfg)) {
            if let Some(asr_mode) = preset.reusable_asr() {
                return self.has_configured_secret(asr_mode, SecretSlot::Primary);
            }
        }
        match cfg.credential_mode {
            CredentialStorageMode::Environment => {
                let var = cfg.api_key_env_var.trim();
                !var.is_empty() && std::env::var(var).ok().is_some_and(|v| !v.trim().is_empty())
            }
            CredentialStorageMode::SessionOnly => self.pipeline.session_store().has_llm(&cfg.account(id)),
            CredentialStorageMode::Keychain => {
                *self.llm_secret_presence_cache.get(&cfg.account(id)).unwrap_or(&false)
            }
        }
    }

    pub fn ai_polish_status_summary(&self) -> String {
        if !self.settings.ai_polish_enabled {
            return ui_text("关");
        }
        if let Some(ref status) = self.last_polish_status {
            if !status.is_empty() {
                return status.clone();
            }
        }
        let title = self.settings.active_rewrite_preset().localized_short_title();
        if self.is_rewrite_configured_cached(None, None) {
            title
        } else {
            ui_text("待配置")
        }
    }

    pub fn open_rewrite_settings(&mut self) {
        self.selected_tab = AppTab::Engines;
        self.refresh_all_llm_secret_presence();
        self.engines_ui.page = EnginesPage::Polish;
        if !self.is_rewrite_configured_cached(None, None) {
            self.view_rewrite_preset(None);
            self.engines_ui.model_picker_open = true;
        }
        self.open_main_tab = Some(AppTab::Engines);
    }

    fn ask_for_rewrite_service(&mut self) {
        self.open_rewrite_settings();
        let preset = self.settings.active_rewrite_preset();
        let title = preset.localized_short_title();
        let msg = if preset.is_local {
            ui_text_fmt("请先在下方选择或填写 {0} 模型", &[&title])
        } else {
            ui_text_fmt("请先在下方填写 {0} API Key 或复用已有 ASR Key", &[&title])
        };
        self.show_banner(msg, false);
    }

    /// None inserts what was said. Without a service it changes nothing and returns `true`,
    /// as the main window should be raised to finish setup.
    pub fn choose_everyday_translation(&mut self, language: Option<qingyu_core::TranslationLanguage>) -> bool {
        if language.is_some() {
            self.refresh_all_llm_secret_presence();
            if !self.pipeline.is_rewrite_configured(None, None) {
                self.ask_for_rewrite_service();
                return true;
            }
        }
        self.settings.dictation_translation = language;
        self.persist_settings();
        false
    }

    /// A tone needs AI polish, so choosing one turns that on. Returns the same as `toggle_ai_polish`.
    pub fn choose_everyday_tone(&mut self, tone: qingyu_core::RewriteToneStyle) -> bool {
        if tone != qingyu_core::RewriteToneStyle::None && !self.settings.ai_polish_enabled && self.toggle_ai_polish(true) {
            return true;
        }
        self.settings.rewrite_tone_style = tone;
        self.persist_settings();
        false
    }

    /// Toggles AI backend polishing. Returns `true` if the main window should be raised to finish setup.
    pub fn toggle_ai_polish(&mut self, enabled: bool) -> bool {
        if enabled {
            self.refresh_all_llm_secret_presence();
            if !self.pipeline.is_rewrite_configured(None, None) {
                self.settings.ai_polish_enabled = false;
                self.settings.sync_legacy_rewrite_fields(None);
                self.persist_settings();
                self.ask_for_rewrite_service();
                return true;
            }
            self.settings.ai_polish_enabled = true;
            self.last_polish_failed = false;
            self.settings.sync_legacy_rewrite_fields(None);
            self.persist_settings();
            let title = self.settings.active_rewrite_preset().localized_short_title();
            let banner = match self.settings.rewrite_trigger_mode {
                RewriteTriggerMode::Always => {
                    ui_text_fmt("已开启 AI 润色（{0} · 全部句子自动触发）", &[&title])
                }
                RewriteTriggerMode::Duration => {
                    let dur_s = self.settings.rewrite_min_duration_seconds.to_string();
                    ui_text_fmt("已开启 AI 润色（{0} · ≥{1} 秒自动触发）", &[&title, &dur_s])
                }
                RewriteTriggerMode::Chars => {
                    let min_s = self.settings.rewrite_min_chars.to_string();
                    ui_text_fmt("已开启 AI 润色（{0} · ≥{1} 字自动触发）", &[&title, &min_s])
                }
            };
            self.show_banner(banner, false);
            false
        } else {
            self.settings.ai_polish_enabled = false;
            if self.pending_direct_polish.is_some() { self.dismiss_hud(); } else { self.cancel_polish(); }
            self.last_polish_status = None;
            self.last_polish_failed = false;
            self.settings.sync_legacy_rewrite_fields(None);
            self.persist_settings();
            self.show_banner(ui_text("已关闭 AI 润色（仅使用本地规则）"), false);
            false
        }
    }

    pub fn test_rewrite_connection(&mut self) {
        if self.is_testing_rewrite {
            return;
        }
        let req_id = Uuid::new_v4();
        self.rewrite_test_request_id = req_id;
        self.is_testing_rewrite = true;
        self.rewrite_test_outcome = None;
        let rewriter = self
            .pipeline
            .make_openai_rewriter(None, None, Duration::from_secs(12));
        let tx = self.tx.clone();
        let repaint = Arc::clone(&self.repaint_ctx);
        let hwnd_shared = Arc::clone(&self.main_hwnd_shared);
        self.rewrite_test_task = Some(self.runtime.spawn(async move {
            let outcome = rewriter.test_connection().await;
            let _ = tx.send(AppMsg::RewriteTested {
                request_id: req_id,
                outcome,
            });
            if let Ok(g) = repaint.lock() {
                if let Some(c) = g.as_ref() {
                    c.request_repaint();
                }
            }
            wake_window_paint(hwnd_shared.load(Ordering::SeqCst));
        }));
    }

    pub fn probe_local_llm_models(&mut self, preset_id: &str) {
        if self.is_probing_local_llm {
            return;
        }
        let req_id = Uuid::new_v4();
        self.local_llm_probe_request_id = req_id;
        self.is_probing_local_llm = true;
        let preset = RewritePresetCatalog::shared().preset(preset_id).clone();
        let endpoint = self.settings.rewrite_config(Some(preset_id)).endpoint;
        let pid = preset_id.to_string();
        let tx = self.tx.clone();
        let repaint = Arc::clone(&self.repaint_ctx);
        let hwnd_shared = Arc::clone(&self.main_hwnd_shared);
        self.local_llm_probe_task = Some(self.runtime.spawn(async move {
            let result = OpenAICompatibleLLMRewriteProvider::probe_local_models(
                &preset,
                Some(&endpoint),
            )
            .await;
            let _ = tx.send(AppMsg::LocalLLMProbed {
                request_id: req_id,
                preset_id: pid,
                result,
            });
            if let Ok(g) = repaint.lock() {
                if let Some(c) = g.as_ref() {
                    c.request_repaint();
                }
            }
            wake_window_paint(hwnd_shared.load(Ordering::SeqCst));
        }));
    }

    fn start_direct_polish(&mut self, session: CandidateSession, in_sandbox: bool) {
        self.abort_polish_task();
        let req_id = Uuid::new_v4();
        self.polish_request_id = req_id;
        self.direct_polish_committed = false;
        self.pending_direct_polish = Some((session.clone(), in_sandbox));
        let budget = Duration::from_secs_f64(self.settings.rewrite_direct_timeout_seconds.clamp(0.5, 10.0));
        let active_ep = self.settings.effective_rewrite_endpoint(None, None);
        let polish_location = if EngineEndpoint::parse_allowed(&active_ep)
            .is_some_and(|u| EngineEndpoint::loopback(&u))
        {
            EngineLocation::Local
        } else {
            EngineLocation::Cloud
        };
        self.hud_mode = HUDMode::Transcribing {
            engine_label: self.settings.active_rewrite_preset().localized_short_title(),
            location: polish_location,
            is_polishing: true,
        };
        if !in_sandbox && self.settings.show_floating_hud {
            self.is_floating_panel_visible = true;
        }
        self.sync_pending_draft();
        self.wake_ui();

        let pipeline = Arc::clone(&self.pipeline);
        let tx = self.tx.clone();
        let repaint = Arc::clone(&self.repaint_ctx);
        let hwnd_shared = Arc::clone(&self.main_hwnd_shared);
        self.polish_task = Some(self.runtime.spawn(async move {
            let raw = session.raw_text.clone();
            let scene = session.scene;
            let bundle = session.active_bundle_id.clone();
            let action = session.action;
            let fut = pipeline.run_llm_polish(&raw, scene, &bundle, Duration::from_secs(12), action);
            tokio::pin!(fut);
            let result = tokio::select! {
                res = &mut fut => res,
                // After a feature shortcut there is no local version to type meanwhile. Wait until the request itself gives up.
                _ = tokio::time::sleep(budget), if action.is_none() => {
                    let _ = tx.send(AppMsg::DirectPolishTimedOut {
                        request_id: req_id,
                        session: session.clone(),
                        in_sandbox,
                    });
                    if let Ok(g) = repaint.lock() {
                        if let Some(c) = g.as_ref() {
                            c.request_repaint();
                        }
                    }
                    wake_window_paint(hwnd_shared.load(Ordering::SeqCst));
                    fut.await
                }
            };
            let _ = tx.send(AppMsg::DirectPolishFinished {
                request_id: req_id,
                session,
                in_sandbox,
                result,
            });
            if let Ok(g) = repaint.lock() {
                if let Some(c) = g.as_ref() {
                    c.request_repaint();
                }
            }
            wake_window_paint(hwnd_shared.load(Ordering::SeqCst));
        }));
    }

    fn start_candidate_polish(&mut self, base: CandidateSession, timeout: Duration) {
        self.abort_polish_task();
        let req_id = Uuid::new_v4();
        self.polish_request_id = req_id;
        let session_id = base.id;
        let raw = base.raw_text;
        let scene = base.scene;
        let bundle = base.active_bundle_id;
        let action = base.action;
        let pipeline = Arc::clone(&self.pipeline);
        let tx = self.tx.clone();
        let repaint = Arc::clone(&self.repaint_ctx);
        let hwnd_shared = Arc::clone(&self.main_hwnd_shared);
        self.polish_task = Some(self.runtime.spawn(async move {
            let result = pipeline.run_llm_polish(&raw, scene, &bundle, timeout, action).await;
            let _ = tx.send(AppMsg::CandidatePolishFinished {
                request_id: req_id,
                session_id,
                result,
            });
            if let Ok(g) = repaint.lock() {
                if let Some(c) = g.as_ref() {
                    c.request_repaint();
                }
            }
            wake_window_paint(hwnd_shared.load(Ordering::SeqCst));
        }));
    }

    pub fn cancel_polish(&mut self) {
        self.abort_polish_task();
        if let HUDMode::Candidates { ref mut session, .. } = self.hud_mode {
            session.is_polishing = false;
        }
    }

    pub fn trigger_manual_polish(&mut self) {
        let info = match &self.hud_mode {
            HUDMode::Candidates { session, .. } if !session.is_private_app => {
                (session.is_polishing, session.clone())
            }
            _ => return,
        };
        if info.0 {
            self.cancel_polish();
            return;
        }
        self.refresh_all_llm_secret_presence();
        if !self.pipeline.is_rewrite_configured(None, None) {
            self.open_rewrite_settings();
            let preset = self.settings.active_rewrite_preset();
            let title = preset.localized_short_title();
            let msg = if preset.is_local {
                ui_text_fmt("请先在下方选择或填写 {0} 模型", &[&title])
            } else {
                ui_text_fmt("请先在下方配置 {0} API Key", &[&title])
            };
            self.show_banner(msg, false);
            return;
        }
        if let HUDMode::Candidates { ref mut session, .. } = self.hud_mode {
            session.is_polishing = true;
            session.polish_rejected = false;
            session.llm_status_note = None;
        }
        self.start_candidate_polish(info.1, Duration::from_secs(12));
    }

    pub fn save_secret(&mut self, value: &str, mode: ASREngineMode, slot: SecretSlot) -> bool {
        let trimmed = value.trim();
        if trimmed.is_empty() || !mode.is_cloud() {
            return false;
        }
        let cfg = self.settings.cloud_config(mode);
        if !self.settings.credential_matches_endpoint(mode, &cfg) {
            // The slot still holds the key of the old address: forget that link before replacing the key.
            self.settings.clear_custom_credential_endpoint(cfg.credential_mode);
            self.persist_settings();
        }
        let res = match cfg.credential_mode {
            CredentialStorageMode::Keychain => {
                if !self.persistent_secrets_available {
                    Err(ui_text("当前环境无法使用系统凭据管理器，请切换为「仅本次生效」或「环境变量」。"))
                } else {
                    self.secret_store.set(mode, slot.is_secondary(), trimmed)
                }
            }
            CredentialStorageMode::SessionOnly => {
                self.pipeline.session_store().set(mode, slot.is_secondary(), trimmed)
            }
            CredentialStorageMode::Environment => return false,
        };
        match res {
            Ok(()) => {
                if mode == ASREngineMode::OpenAICompatibleCloud {
                    self.settings
                        .bind_custom_credential_endpoint(cfg.credential_mode, cfg.endpoint.clone());
                    self.persist_settings();
                }
                if cfg.credential_mode == CredentialStorageMode::Keychain {
                    self.secret_presence_cache.insert((mode, slot), true);
                }
                self.show_banner(ui_text("密钥已安全保存"), false);
                self.refresh_engine_health();
                true
            }
            Err(err) => {
                self.show_banner(err, false);
                false
            }
        }
    }

    pub fn clear_secret(&mut self, mode: ASREngineMode, slot: SecretSlot) {
        let cfg = self.settings.cloud_config(mode);
        match cfg.credential_mode {
            CredentialStorageMode::Keychain => {
                if self.persistent_secrets_available {
                    let _ = self.secret_store.delete(mode, slot.is_secondary());
                }
                self.secret_presence_cache.insert((mode, slot), false);
            }
            CredentialStorageMode::SessionOnly => {
                let _ = self.pipeline.session_store().delete(mode, slot.is_secondary());
            }
            CredentialStorageMode::Environment => {}
        }
        if mode == ASREngineMode::OpenAICompatibleCloud {
            self.settings.clear_custom_credential_endpoint(cfg.credential_mode);
            self.persist_settings();
        }
        self.show_banner(ui_text("已清除密钥"), false);
        self.refresh_engine_health();
    }

    pub fn is_provider_quick_ready(&self, mode: ASREngineMode) -> bool {
        if !mode.is_cloud() {
            return self.engine_health.is_healthy && self.engine_health.location == EngineLocation::Local;
        }
        let cfg = self.settings.cloud_config(mode);
        if !mode.accepts_endpoint(&cfg.endpoint) {
            return false;
        }
        if mode == ASREngineMode::OpenAICompatibleCloud
            && extract_host(&cfg.endpoint).as_deref().is_some_and(is_loopback_host)
        {
            return true;
        }
        if !self.settings.is_upload_consented(mode) {
            return false;
        }
        let has_p = self.has_configured_secret(mode, SecretSlot::Primary);
        if mode == ASREngineMode::VolcengineDoubao && cfg.volc_auth_mode == VolcengineAuthMode::AppKeyPair {
            has_p && self.has_configured_secret(mode, SecretSlot::Secondary)
        } else {
            has_p
        }
    }

    fn manages_local_resident(&self) -> bool {
        self.settings.asr_mode == ASREngineMode::LocalQwenHTTP
            && self.local_service_status.autostart_enabled
            && local_is_default_address(&self.settings.local_qwen_url)
    }

    fn should_recover_resident(&self) -> bool {
        // With autostart enabled the client probes 8412, then 18412. Offline
        // means both refused the connection. A busy/loading server is still alive.
        self.manages_local_resident()
            && self.engine_health.local_state == Some(LocalServiceState::Offline)
            && !self.local_service_status.running
            && self.local_install.is_complete()
            && !self.changing_local_service
            && !self.resident_recovery_attempted
    }

    fn showing_local_recheck(&self) -> bool {
        self.hud_recheck_for == Some(self.active_request_id)
            && self.settings.asr_mode == ASREngineMode::LocalQwenHTTP
            && matches!(&self.hud_mode, HUDMode::Error(info)
                if info.can_recheck_engine && info.location == EngineLocation::Local)
    }

    fn update_local_recheck(&mut self) {
        if !self.showing_local_recheck() {
            return;
        }
        if let HUDMode::Error(info) = &mut self.hud_mode {
            if self.changing_local_service {
                info.title = ui_text("等待常驻服务连接");
                info.message = ui_text("正在检测…");
            } else {
                info.title = self.engine_health.title.clone();
                info.message = self.engine_health.detail.clone();
                if self.engine_health.is_healthy {
                    self.hud_recheck_for = None;
                } else if let Some(error) = &self.local_service_message {
                    info.message = error.clone();
                }
            }
        }
    }

    pub fn recheck_engine(&mut self) {
        if !self.changing_local_service {
            // One automatic attempt per outage. An explicit click can retry
            // after a failed launch without writing the user's login settings.
            self.resident_recovery_attempted = false;
            self.local_service_message = None;
        }
        self.hud_recheck_for = Some(self.active_request_id);
        if self.showing_local_recheck() {
            if let HUDMode::Error(info) = &mut self.hud_mode {
                info.title = ui_text("检测中…");
            }
        } else {
            self.hud_recheck_for = None;
        }
        self.refresh_engine_health();
    }

    pub fn refresh_engine_health(&mut self) {
        self.check_engine_health_in_background(false);
    }

    fn check_engine_health_in_background(&mut self, reuse_install: bool) {
        if self.preview.is_some() {
            return;
        }
        let req_id = Uuid::new_v4();
        self.health_request_id = req_id;
        self.is_checking_health = true;
        let pipeline = Arc::clone(&self.pipeline);
        let tx = self.tx.clone();
        let repaint = Arc::clone(&self.repaint_ctx);
        let hwnd_shared = Arc::clone(&self.main_hwnd_shared);
        let is_local = self.settings.asr_mode == ASREngineMode::LocalQwenHTTP;
        let address = self.settings.local_qwen_url.clone();
        let timeout = self.settings.asr_timeout_seconds;
        let cached_install = reuse_install.then(|| self.local_install.clone());
        self.runtime.spawn(async move {
            let (install, service, health) = if is_local {
                let st = LocalServiceController::status();
                let view_st = LocalServiceViewStatus {
                    running: st.running,
                    autostart_enabled: st.autostart_enabled,
                };
                // Do not mutate live routing until the UI accepts this request ID.
                let client = LocalQwenASRClient::new(address, timeout, view_st.running || view_st.autostart_enabled);
                let health = client.check_health().await;
                // Avoid walking the model caches on every tray heartbeat.
                let install = cached_install
                    .filter(|_| health.local_state != Some(LocalServiceState::Offline))
                    .unwrap_or_else(LocalASRInstallation::discover);
                (install, view_st, health)
            } else {
                let client = pipeline.make_asr_client(None, None, true);
                (LocalASRInstallation::default(), LocalServiceViewStatus::default(), client.check_health().await)
            };
            let _ = tx.send(AppMsg::HealthChecked {
                request_id: req_id,
                health,
                install,
                service,
            });
            if let Ok(g) = repaint.lock() {
                if let Some(c) = g.as_ref() {
                    c.request_repaint();
                }
            }
            wake_window_paint(hwnd_shared.load(Ordering::SeqCst));
        });
    }

    // MARK: - Local ASR setup & resident control

    pub fn choose_local_model_folder(&mut self) {
        let Some(folder) = rfd::FileDialog::new()
            .set_title(&ui_text("选择 Qwen3-ASR 模型文件夹"))
            .pick_folder()
        else {
            return;
        };
        if !is_valid_model_dir(&folder) {
            self.local_service_message = Some(ui_text(
                "所选文件夹不是有效的 Qwen3-ASR 模型目录（需包含 config.json 与完整的 .safetensors 权重文件）。",
            ));
            self.show_banner(ui_text("模型目录无效"), false);
            return;
        }
        match LocalASRInstallation::save_selected_model(&folder) {
            Ok(_) => {
                self.local_service_message = None;
                self.show_banner(ui_text("已保存模型目录"), false);
                self.refresh_engine_health();
            }
            Err(err) => {
                self.local_service_message = Some(err);
            }
        }
    }

    fn begin_resident_change(&mut self) {
        // A status read begun before start/stop cannot decide whether to restart.
        self.health_request_id = Uuid::new_v4();
        self.is_checking_health = false;
        self.changing_local_service = true;
        self.resident_recovery_attempted = true;
    }

    pub fn start_local_resident(&mut self, enable_autostart: bool) {
        if self.changing_local_service {
            return;
        }
        let Some(python) = self.local_install.python.clone() else {
            self.local_service_message = Some(ui_text("未找到 Python 虚拟环境"));
            return;
        };
        let Some(model) = self.local_install.model.clone() else {
            self.local_service_message = Some(ui_text("未找到有效模型文件夹"));
            return;
        };
        self.begin_resident_change();
        self.local_service_message = None;
        let tx = self.tx.clone();
        let repaint = Arc::clone(&self.repaint_ctx);
        let hwnd_shared = Arc::clone(&self.main_hwnd_shared);
        self.runtime.spawn_blocking(move || {
            let res = LocalServiceController::ensure_worker_script_extracted(LOCAL_WORKER_PY)
                .and_then(|script| {
                    LocalServiceController::start(&python, &model, &script)?;
                    if enable_autostart {
                        LocalServiceController::set_autostart(
                            true,
                            Some(&python),
                            Some(&model),
                            Some(&script),
                        )?;
                    }
                    Ok(())
                });
            let _ = tx.send(AppMsg::LocalServiceToggled {
                enabled: true,
                result: res,
            });
            if let Ok(g) = repaint.lock() {
                if let Some(c) = g.as_ref() {
                    c.request_repaint();
                }
            }
            wake_window_paint(hwnd_shared.load(Ordering::SeqCst));
        });
    }

    pub fn stop_local_resident(&mut self) {
        if self.changing_local_service {
            return;
        }
        self.begin_resident_change();
        let tx = self.tx.clone();
        let repaint = Arc::clone(&self.repaint_ctx);
        let hwnd_shared = Arc::clone(&self.main_hwnd_shared);
        self.runtime.spawn_blocking(move || {
            let res = LocalServiceController::stop();
            let res = res.and(LocalServiceController::set_autostart(false, None, None, None));
            let _ = tx.send(AppMsg::LocalServiceToggled {
                enabled: false,
                result: res,
            });
            if let Ok(g) = repaint.lock() {
                if let Some(c) = g.as_ref() {
                    c.request_repaint();
                }
            }
            wake_window_paint(hwnd_shared.load(Ordering::SeqCst));
        });
    }

    pub fn set_local_resident_autostart(&mut self, enabled: bool) {
        let script = LocalServiceController::ensure_worker_script_extracted(LOCAL_WORKER_PY).ok();
        let res = LocalServiceController::set_autostart(
            enabled,
            self.local_install.python.as_deref(),
            self.local_install.model.as_deref(),
            script.as_deref(),
        );
        match res {
            Ok(()) => {
                self.local_service_status.autostart_enabled = enabled;
                self.resident_recovery_attempted = false;
                self.pipeline
                    .set_local_agent_enabled(self.local_service_status.running || enabled);
                self.refresh_engine_health();
            }
            Err(err) => {
                self.local_service_message = Some(err.clone());
                self.show_banner(err, false);
            }
        }
    }

    // MARK: - Permissions, Hotkey, Updates, Shell

    pub fn begin_hotkey_capture(&mut self) {
        if let Some(ref mgr) = self.hotkey_manager {
            let window = self.main_hwnd_shared.load(Ordering::SeqCst);
            if window == 0 || !mgr.is_active() { return; }
            mgr.configure(self.settings.hotkey_preset, self.settings.active_hotkey(),
                          self.settings.active_dictation_shortcuts(), window);
        }
        self.capturing_hotkey = true;
        self.hotkey_draft = None;
    }

    pub fn begin_cancel_capture(&mut self) {
        self.begin_hotkey_capture();
        self.capturing_cancel_key = self.capturing_hotkey;
    }

    pub fn begin_action_capture(&mut self, action: DictationAction) {
        self.begin_hotkey_capture();
        self.capturing_action = self.capturing_hotkey.then_some(action);
    }

    pub fn select_action_key(&mut self, action: DictationAction, key: CustomHotkey) {
        if self.settings.shortcut_problem(key, action).is_some() { return; }
        self.settings.set_hotkey_for(action, Some(key));
        self.end_hotkey_capture();
        self.persist_settings();
    }

    /// Clears the key of a shortcut that is always listed, and removes any other.
    pub fn remove_shortcut(&mut self, action: DictationAction) {
        self.settings.remove_shortcut(action);
        self.end_hotkey_capture();
        self.persist_settings();
    }

    pub fn change_shortcut(&mut self, action: DictationAction, other: DictationAction) {
        self.settings.change_shortcut(action, other);
        self.end_hotkey_capture();
        self.persist_settings();
    }

    pub fn select_cancel_key(&mut self, key: Option<CustomHotkey>) {
        if key.is_some_and(|k| !k.is_valid() || self.settings.conflicts_with_trigger(k)) { return; }
        self.settings.cancel_hotkey = key.map(|k| CustomHotkey { hold: false, ..k });
        self.end_hotkey_capture();
        self.persist_settings();
        self.sync_cancel_key();
    }

    pub fn end_hotkey_capture(&mut self) {
        self.capturing_hotkey = false;
        self.capturing_cancel_key = false;
        self.capturing_action = None;
        self.hotkey_draft = None;
        if let Some(ref mgr) = self.hotkey_manager {
            mgr.configure(self.settings.hotkey_preset, self.settings.active_hotkey(),
                          self.settings.active_dictation_shortcuts(), 0);
            self.hotkey_registration_failed = !mgr.is_active();
        }
    }

    pub fn select_custom_hotkey(&mut self, shortcut: CustomHotkey) {
        self.settings.set_custom_hotkey(shortcut);
        self.end_hotkey_capture();
        self.persist_settings();
    }

    pub fn select_hotkey_preset(&mut self, preset: HotkeyPreset) {
        self.settings.set_hotkey_preset(preset);
        self.end_hotkey_capture();
        self.persist_settings();
    }

    pub fn refresh_permissions(&mut self) {
        self.mic_permission = AudioRecorder::check_permission();
        self.has_input_device = AudioRecorder::has_input_device();
        self.app_autostart_enabled = is_app_autostart_enabled();
    }

    pub fn set_autostart(&mut self, enabled: bool) {
        match set_app_autostart(enabled) {
            Ok(()) => self.app_autostart_enabled = enabled,
            Err(err) => self.show_banner(err, false),
        }
    }

    pub fn open_mic_settings(&mut self) {
        if let Err(err) = open_system_mic_settings() {
            self.show_banner(err, false);
        }
    }

    pub fn open_recovered_audio_folder(&mut self) {
        let dir = AudioRecorder::audio_temp_dir();
        if let Err(err) = open_folder(&dir) {
            self.show_banner(err, false);
        }
    }

    pub fn delete_recovered_audio_files(&mut self) {
        let paths: Vec<PathBuf> = self.recovered_audio_files.drain(..).map(|a| a.path).collect();
        let removed = AudioRecorder::delete_recovered_files(&paths);
        if removed > 0 {
            self.show_banner(ui_text("已删除未识别的录音"), false);
        }
    }

    /// Hides the notice. The files stay for 7 days, except private ones, which nothing else would show.
    pub fn dismiss_recovered_audio_notice(&mut self) {
        for audio in self.recovered_audio_files.drain(..) {
            if AudioRecorder::is_private_recording(&audio.path) {
                AudioRecorder::cleanup_file(&audio.path);
            }
        }
    }

    pub fn copy_unconfirmed_private_text(&mut self) {
        let Some((_, text)) = self.unconfirmed_private_text.front().cloned() else { return };
        if self.copy_text(&text) {
            self.unconfirmed_private_text.pop_front();
            self.show_banner(ui_text("已复制到剪贴板"), false);
        } else {
            self.show_banner(ui_text("剪贴板写入失败，请重试"), false);
        }
    }

    pub fn open_data_folder(&mut self) {
        let path: &Path = &self.data_directory;
        if let Err(err) = open_folder(path) {
            self.show_banner(err, false);
        }
    }

    pub fn open_external_url(&mut self, url: &str) {
        if let Err(err) = open_url(url) {
            self.show_banner(err, false);
        }
    }

    pub fn open_release_page(&mut self) {
        let url = self
            .available_release
            .as_ref()
            .map(|r| r.page_url().to_string())
            .unwrap_or_else(|| RELEASE_PAGE_URL.to_string());
        self.open_external_url(&url);
    }

    fn is_dictation_active(&self) -> bool {
        self.recorder.is_recording()
            || matches!(
                self.hud_mode,
                HUDMode::Recording { .. }
                    | HUDMode::Transcribing { .. }
                    | HUDMode::Candidates { .. }
                    | HUDMode::FocusMismatch(_)
            )
    }

    /// Restarting now would interrupt or lose something. Other recordings survive a restart.
    pub fn is_dictation_busy(&self) -> bool {
        self.is_dictation_active()
            || self.preserved_audio_path.is_some()
            || self.history_draft.is_some()
            || !self.finishing.is_empty()
            || !self.unconfirmed_private_text.is_empty()
            || self.recovered_audio_files.iter().any(|a| AudioRecorder::is_private_recording(&a.path))
    }

    pub fn restore_cached_release(&mut self) {
        if let Some(rel) = self.ui_preferences.cached_release.clone() {
            if rel.is_newer_than(APP_VERSION) {
                self.available_release = Some(rel);
            } else {
                self.ui_preferences.cached_release = None;
                self.persist_ui_preferences();
            }
        }
    }

    pub fn apply_ready_update(&mut self) {
        if self.is_dictation_busy() {
            self.show_update_dialog = false;
            self.show_banner(ui_text("请先完成当前听写或编辑，再重启安装"), false);
            return;
        }
        if let UpdateDownloadState::ReadyToInstall(path) = self.update_state.clone() {
            self.install_downloaded_update(path);
        }
    }

    fn install_downloaded_update(&mut self, installer_path: PathBuf) {
        let Some(install_dir) = self.windows_install_dir.clone() else {
            self.update_state = UpdateDownloadState::Failed(ui_text(
                "当前为便携版，暂不支持自动覆盖升级。请前往 GitHub 页面下载新版压缩包并解压替换。",
            ));
            self.cleanup_update_work_dir();
            return;
        };
        if !installer_path.is_file() {
            self.update_state = UpdateDownloadState::Idle;
            self.start_update_download();
            return;
        }
        self.update_state = UpdateDownloadState::Installing;
        self.show_update_dialog = true;
        match launch_windows_silent_installer(&installer_path, &install_dir, current_process_id()) {
            Ok(()) => {
                self.launching_updater = true;
                self.is_quitting = true;
            }
            Err(err) => {
                self.update_state =
                    UpdateDownloadState::Failed(ui_text_fmt("无法启动更新程序：{0}", &[&err]));
                self.cleanup_update_work_dir();
            }
        }
    }

    pub fn maybe_auto_check_updates(&mut self) {
        if !self.system_hooks_enabled || !self.ui_preferences.automatically_check_for_updates {
            return;
        }
        if should_auto_check(self.ui_preferences.last_release_check, Utc::now()) {
            self.check_updates(false);
        }
    }

    pub fn check_updates(&mut self, manual: bool) {
        if self.update_state.is_active() || self.update_state.is_ready() {
            if manual {
                self.show_update_dialog = true;
            }
            return;
        }
        if self.checking_updates {
            return;
        }
        self.checking_updates = true;
        let api_base = env_update_api_base();
        let tx = self.tx.clone();
        let repaint = Arc::clone(&self.repaint_ctx);
        let hwnd_shared = Arc::clone(&self.main_hwnd_shared);
        self.runtime.spawn(async move {
            let res = check_latest_release(api_base.as_deref())
                .await
                .map_err(|e| e.to_string());
            let _ = tx.send(AppMsg::UpdateChecked { manual, result: res });
            if let Ok(g) = repaint.lock() {
                if let Some(c) = g.as_ref() {
                    c.request_repaint();
                }
            }
            wake_window_paint(hwnd_shared.load(Ordering::SeqCst));
        });
    }

    pub fn dismiss_update_dialog(&mut self) {
        if let Some(ref rel) = self.available_release {
            self.dismissed_update_tag = Some(rel.tag_name.clone());
        }
        self.show_update_dialog = false;
    }

    pub fn start_update_download(&mut self) {
        if self.update_state.is_active() {
            return;
        }
        if self.update_state.is_ready() {
            self.apply_ready_update();
            return;
        }
        let Some(release) = self.available_release.clone() else {
            return;
        };
        if self.windows_install_dir.is_none() {
            self.update_state = UpdateDownloadState::Failed(ui_text(
                "当前为便携版，暂不支持自动覆盖升级。请前往 GitHub 页面下载新版压缩包并解压替换。",
            ));
            return;
        }
        let Some(asset) = release.preferred_windows_setup_asset().cloned() else {
            self.update_state = UpdateDownloadState::Failed(ui_text(
                "未找到适用于当前系统的安装包，请前往 GitHub 页面手动下载。",
            ));
            return;
        };
        let Some(checksums) = release.checksums_asset().cloned() else {
            self.update_state = UpdateDownloadState::Failed(ui_text(
                "发布包缺少 SHA-256 校验文件，请前往 GitHub 页面手动下载。",
            ));
            return;
        };

        self.cleanup_update_work_dir();
        let id = Uuid::new_v4();
        let work_dir = std::env::temp_dir().join(format!("qingyu-update-{id}"));
        let safe_name = Path::new(&asset.name)
            .file_name()
            .and_then(|n| n.to_str())
            .filter(|n| !n.is_empty() && *n != "." && *n != "..")
            .unwrap_or("QingYu-setup.exe")
            .to_string();
        let dest_path = work_dir.join(safe_name);
        let allow_loopback = env_update_api_base().is_some();

        self.update_download_id = id;
        self.update_work_dir = Some(work_dir);
        self.update_state = UpdateDownloadState::Downloading {
            downloaded: 0,
            total: asset.size,
        };
        self.show_update_dialog = true;

        let tx = self.tx.clone();
        let repaint = Arc::clone(&self.repaint_ctx);
        let hwnd_shared = Arc::clone(&self.main_hwnd_shared);
        let msg_missing = ui_text("发布包缺少 SHA-256 校验文件，请前往 GitHub 页面手动下载。");
        let msg_mismatch = ui_text("安装包 SHA-256 校验失败，请重试或前往 GitHub 页面下载。");
        let handle = self.runtime.spawn(async move {
            let tx_p = tx.clone();
            let repaint_p = Arc::clone(&repaint);
            let hwnd_p = Arc::clone(&hwnd_shared);
            let res = download_and_verify_asset(
                &asset.browser_download_url,
                &asset.name,
                &checksums.browser_download_url,
                &dest_path,
                allow_loopback,
                move |downloaded, total| {
                    let _ = tx_p.send(AppMsg::UpdateDownloadProgress {
                        id,
                        downloaded,
                        total: if total > 0 { total } else { asset.size },
                    });
                    if let Ok(g) = repaint_p.lock() {
                        if let Some(c) = g.as_ref() {
                            c.request_repaint();
                        }
                    }
                    wake_window_paint(hwnd_p.load(Ordering::SeqCst));
                },
            )
            .await
            .map_err(|err| match err {
                UpdateCheckError::MissingChecksum(_) => msg_missing,
                UpdateCheckError::ChecksumMismatch => msg_mismatch,
                other => ui_text_fmt("下载失败：{0}", &[&other.to_string()]),
            });
            let _ = tx.send(AppMsg::UpdateDownloadFinished {
                id,
                installer_path: dest_path,
                result: res,
            });
            if let Ok(g) = repaint.lock() {
                if let Some(c) = g.as_ref() {
                    c.request_repaint();
                }
            }
            wake_window_paint(hwnd_shared.load(Ordering::SeqCst));
        });
        self.update_download_task = Some(handle);
    }

    pub fn cancel_update_download(&mut self) {
        self.update_download_id = Uuid::nil();
        if let Some(h) = self.update_download_task.take() {
            h.abort();
        }
        self.update_state = UpdateDownloadState::Idle;
        self.cleanup_update_work_dir();
    }

    fn cleanup_update_work_dir(&mut self) {
        if let Some(dir) = self.update_work_dir.take() {
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    pub fn set_launcher(&mut self, next: LauncherState) {
        self.launcher = next;
    }

    pub fn active_monitor(&self) -> MonitorInfo {
        if let Some(pos) = self.hud_position {
            if let Some(did) = pos.display_id {
                if let Some(found) = all_monitors().into_iter().find(|m| m.id == did) {
                    return found;
                }
            }
        }
        current_monitor_work_area()
    }

    pub fn update_tray_labels(&self) {
        if let Some(ref tray) = self.system_tray {
            tray.update_labels(
                &ui_text("打开主窗口"),
                &ui_text(if self.recorder.is_recording() { "结束听写" } else { "开始听写" }),
                &ui_text("桌面浮标"),
                &ui_text("退出"),
            );
        }
    }

    pub fn shutdown(&mut self) {
        self.discard_edit_tracking();
        self.end_xasr_preview();
        self.preserve_pending_direct_polish();
        self.set_aside_unfinished();
        self.abort_active_task();
        self.abort_polish_task();
        for (_, earlier) in self.finishing.drain() {
            earlier.task.abort();
        }
        if let Some(h) = self.rewrite_test_task.take() {
            h.abort();
        }
        if let Some(h) = self.local_llm_probe_task.take() {
            h.abort();
        }
        if let Some(h) = self.update_download_task.take() {
            h.abort();
        }
        if !self.launching_updater {
            self.cleanup_update_work_dir();
        }
        self.window_context.cancel();
        // Quitting is not a decision to throw speech away: offer it again on the next start.
        if let Ok(Some(audio)) = self.recorder.stop() {
            self.in_flight_owned_audio.insert(audio.path);
        }
        if self.preview.is_none() {
            if let Ok(guard) = self.store.lock() {
                guard.clear_pending_draft();
            }
            self.last_saved_draft = None;
        }
        let recovered = self.recovered_audio_files.drain(..).map(|a| a.path);
        for path in self.in_flight_owned_audio.drain().chain(recovered) {
            if AudioRecorder::preserve_recording(&path).is_none() {
                AudioRecorder::cleanup_file(&path);
            }
        }
        if let Some(ref mgr) = self.hotkey_manager {
            mgr.stop();
        }
        if let Some(ref tray) = self.system_tray {
            tray.stop();
        }
        if let Some(ref dir) = self.temp_preview_dir {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

impl Drop for AppState {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            return;
        }
        if self.preserved_audio_delete_on_success {
            if let Some(path) = self.preserved_audio_path.as_ref() {
                let _ = AudioRecorder::preserve_recording(path);
            }
        }
        for path in &self.in_flight_owned_audio {
            let _ = AudioRecorder::preserve_recording(path);
        }
    }
}

/// How long after a focus-loss close a click on the tray icon still counts as "close", not "open".
const TRAY_REOPEN_GUARD: Duration = Duration::from_millis(400);
const ACTIVATION_TIMEOUT: Duration = Duration::from_millis(300);
const ACTIVATION_POLL: Duration = Duration::from_millis(10);

fn engine_location_for(settings: &AppSettings, mode: ASREngineMode) -> EngineLocation {
    match mode {
        ASREngineMode::LocalQwenHTTP => EngineLocation::Local,
        ASREngineMode::OpenAICompatibleCloud
            if extract_host(&settings.cloud_config(mode).endpoint)
                .as_deref()
                .is_some_and(is_loopback_host) =>
        {
            EngineLocation::Local
        }
        _ => EngineLocation::Cloud,
    }
}

/// `true` for our own windows and for shell surfaces, neither of which is a dictation target.
fn is_own_or_shell_window(f: &FocusSnapshot) -> bool {
    f.target.pid == std::process::id() as i32
        || f.target.bundle_id.eq_ignore_ascii_case(TextInjector::self_bundle_id())
        || is_shell_taskbar_window(f.hwnd)
}

/// Finds the window dictation should go to and makes sure it is in front, so the password-field
/// check and private-app routing look at the real target.
///
/// `preferred_hwnd` wins over the current foreground: after a tray menu or popover closes, Windows
/// may already have activated some other app that merely happens to be next in Z-order.
fn resolve_dictation_focus(preferred_hwnd: Option<usize>) -> Option<FocusSnapshot> {
    let restore = match preferred_hwnd {
        Some(hwnd) => hwnd,
        None => match TextInjector::capture_focus().filter(|f| !is_own_or_shell_window(f)) {
            Some(current) => return Some(current),
            None => last_external_foreground_window()?,
        },
    };
    activate_and_wait(restore, Duration::from_millis(60));
    // Another app can take focus during the caret delay. Always capture the
    // intended HWND, including when Windows refused or delayed activation.
    TextInjector::capture_focus_for_hwnd(restore).filter(|f| !is_own_or_shell_window(f))
}

/// Give the target a chance to restore its caret. Callers must still check the
/// actual window at capture or paste time.
fn activate_and_wait(hwnd: usize, settle: Duration) {
    if hwnd == 0 || TextInjector::foreground_hwnd() == Some(hwnd) {
        return;
    }
    TextInjector::activate_window(hwnd);
    let deadline = Instant::now() + ACTIVATION_TIMEOUT;
    while TextInjector::foreground_hwnd() != Some(hwnd) {
        if Instant::now() >= deadline {
            return;
        }
        std::thread::sleep(ACTIVATION_POLL);
    }
    std::thread::sleep(settle);
}

/// WinUI/XAML (e.g. Win11 Notepad `RichEditD2DPT`) and Electron editors need a moment after
/// activation before they accept `Ctrl+V`.
fn activate_and_wait_for_target(hwnd: usize) {
    activate_and_wait(hwnd, Duration::from_millis(160));
}

pub fn local_is_default_address(url: &str) -> bool {
    LocalQwenASRClient::is_default_address(url)
}

pub fn mic_permission_label(status: MicPermissionStatus) -> String {
    match status {
        MicPermissionStatus::Granted => ui_text("已允许"),
        MicPermissionStatus::Denied => ui_text("已拒绝"),
        MicPermissionStatus::Restricted => ui_text("受限"),
        MicPermissionStatus::Unknown => ui_text("未请求"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PRIVATE_APP: &str = "keepass.exe";

    fn preview_state() -> AppState {
        let dir = std::env::temp_dir().join(Uuid::new_v4().to_string());
        AppState::new(Some(dir), Some(PreviewConfig {
            dark: false,
            language: InterfaceLanguage::ZhHans,
            palette: AppPalette::MonoWarmGray,
            pearl: qingyu_core::PearlColour::Dawn,
            page_height: None,
        }), false)
    }

    #[test]
    fn resident_recovery_only_for_missing_opted_in_local_worker() {
        let mut state = preview_state();
        state.settings.asr_mode = ASREngineMode::LocalQwenHTTP;
        state.settings.local_qwen_url = LocalQwenASRClient::SHARED_ADDRESS.into();
        state.local_install = LocalASRInstallation {
            python: Some("python.exe".into()),
            model: Some("model".into()),
        };
        state.local_service_status = LocalServiceViewStatus { running: false, autostart_enabled: true };
        state.engine_health = EngineHealth::new(
            false, EngineLocation::Local, "offline", "", None, Some(LocalServiceState::Offline),
        );
        assert!(state.should_recover_resident());
        for status in [
            LocalServiceState::Shared, LocalServiceState::Resident, LocalServiceState::ResidentWithConflict,
            LocalServiceState::Busy, LocalServiceState::Loading, LocalServiceState::Failed, LocalServiceState::Conflict,
        ] {
            state.engine_health.local_state = Some(status);
            assert!(!state.should_recover_resident(), "{status:?}");
        }
        state.engine_health.local_state = Some(LocalServiceState::Offline);
        state.local_service_status.running = true;
        assert!(!state.should_recover_resident());
        state.local_service_status.running = false;
        state.local_service_status.autostart_enabled = false;
        assert!(!state.should_recover_resident());
        state.local_service_status.autostart_enabled = true;
        state.changing_local_service = true;
        assert!(!state.should_recover_resident());
        state.changing_local_service = false;
        state.resident_recovery_attempted = true;
        assert!(!state.should_recover_resident());
        state.recheck_engine();
        assert!(state.should_recover_resident());
        for address in [LocalQwenASRClient::SENSE_VOICE_ADDRESS, LocalQwenASRClient::PARAFORMER_ADDRESS, "http://127.0.0.1:9111"] {
            state.settings.local_qwen_url = address.into();
            assert!(!state.should_recover_resident());
        }
        state.settings.local_qwen_url = LocalQwenASRClient::SHARED_ADDRESS.into();
        state.settings.asr_mode = ASREngineMode::OpenAI;
        assert!(!state.should_recover_resident());
        state.settings.asr_mode = ASREngineMode::LocalQwenHTTP;
        state.local_install.python = None;
        assert!(!state.should_recover_resident());
    }

    #[test]
    fn manual_recheck_updates_only_current_error_and_keeps_retry_audio() {
        let mut state = preview_state();
        state.settings.asr_mode = ASREngineMode::LocalQwenHTTP;
        state.hud_mode = HUDMode::Error(HUDErrorInfo {
            kind: HUDErrorKind::EngineUnavailable,
            title: "old".into(),
            message: "offline".into(),
            location: EngineLocation::Local,
            can_retry_audio: true,
            can_retry_recording: false,
            can_open_mic_settings: false,
            can_recheck_engine: true,
            preserved_text: None,
        });
        let audio = PathBuf::from("retry-fixture.wav");
        state.preserved_audio_path = Some(audio.clone());
        state.recheck_engine();
        let check = |request_id, ready| AppMsg::HealthChecked {
            request_id,
            health: if ready {
                EngineHealth::new(true, EngineLocation::Local, "ready", "connected", None, Some(LocalServiceState::Resident))
            } else {
                EngineHealth::new(false, EngineLocation::Local, "loading", "starting", None, Some(LocalServiceState::Loading))
            },
            install: LocalASRInstallation::default(),
            service: LocalServiceViewStatus { running: true, autostart_enabled: true },
        };
        let ctx = egui::Context::default();
        state.tx.send(check(Uuid::new_v4(), true)).unwrap();
        state.drain_messages(&ctx);
        assert!(matches!(&state.hud_mode, HUDMode::Error(e) if e.title == ui_text("检测中…")));
        state.tx.send(check(state.health_request_id, false)).unwrap();
        state.drain_messages(&ctx);
        assert!(matches!(&state.hud_mode, HUDMode::Error(e) if e.title == "loading"));
        state.tx.send(check(state.health_request_id, true)).unwrap();
        state.drain_messages(&ctx);
        assert!(matches!(&state.hud_mode, HUDMode::Error(e)
            if e.title == "ready" && e.message == "connected" && e.can_retry_audio));
        assert_eq!(state.preserved_audio_path.as_ref(), Some(&audio));
        assert!(state.hud_recheck_for.is_none());
        state.recheck_engine();
        let stale = state.health_request_id;
        state.settings.local_qwen_url = "http://127.0.0.1:9998".into();
        state.persist_settings();
        state.tx.send(check(stale, true)).unwrap();
        state.drain_messages(&ctx);
        assert!(matches!(&state.hud_mode, HUDMode::Error(e) if e.title == ui_text("引擎已切换")));
        state.recheck_engine();
        state.active_request_id = Uuid::new_v4();
        if let HUDMode::Error(ref mut e) = state.hud_mode {
            e.title = "new error".into();
        }
        state.tx.send(check(state.health_request_id, true)).unwrap();
        state.drain_messages(&ctx);
        assert!(matches!(&state.hud_mode, HUDMode::Error(e) if e.title == "new error"));
    }

    #[test]
    fn changing_cloud_while_recording_retains_retry_and_defers_install() {
        let mut state = preview_state();
        let recorded = AudioDestination::resolve(&cloud_settings(), None);
        state.settings.asr_mode = ASREngineMode::OpenAI;
        let path = std::env::temp_dir().join(format!("{}.wav", Uuid::new_v4()));
        std::fs::write(&path, b"test").unwrap();
        state.start_transcription(path.clone(), 900, true, recorded.clone(), true);
        assert_eq!(state.preserved_audio_destination.as_ref(), Some(&recorded));
        assert_eq!(state.preserved_audio_path.as_ref(), Some(&path));
        assert!(state.is_dictation_busy() && path.is_file());
        assert!(matches!(state.hud_mode, HUDMode::Error(ref e) if e.can_retry_audio));
        state.clear_preserved_audio();
        assert!(!path.exists());
        assert!(!state.is_dictation_busy());
    }

    /// The state left behind once `stop_recording_and_transcribe` has handed the audio over.
    fn transcribing(state: &mut AppState, name: &str) -> (Uuid, PathBuf) {
        let path = AudioRecorder::audio_temp_dir().join(format!("{name}{}.wav", Uuid::new_v4()));
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, vec![1u8; 44 + 32_000]).unwrap();
        let id = Uuid::new_v4();
        state.recording_in_sandbox = false;
        state.active_request_id = id;
        state.active_transcription_audio = Some((path.clone(), 1000, false, state.current_audio_destination(true)));
        state.in_flight_owned_audio.insert(path.clone());
        state.active_task = Some(state.runtime.spawn(std::future::pending()));
        state.hud_mode = HUDMode::Transcribing {
            engine_label: "test".into(), location: EngineLocation::Local, is_polishing: false,
        };
        (id, path)
    }

    /// What `begin_recording` does with the previous dictation, without opening a microphone.
    fn press_hotkey_again(state: &mut AppState) {
        state.preserve_pending_direct_polish();
        state.set_aside_unfinished();
        state.detach_transcription();
        state.active_request_id = Uuid::new_v4();
        state.abort_active_task();
        state.hud_mode = HUDMode::Hidden;
    }

    fn finish(state: &mut AppState, id: Uuid, path: &Path, result: Result<(CandidateSession, bool), ASRError>) {
        state.tx.send(AppMsg::Transcribed {
            request_id: id, audio_path: path.to_owned(), in_sandbox: false, result, delete_on_success: true, action: None,
        }).unwrap();
        state.drain_messages(&egui::Context::default());
    }

    struct MockService {
        port: u16,
        stop: std::sync::mpsc::Sender<()>,
        task: Option<std::thread::JoinHandle<()>>,
    }

    impl Drop for MockService {
        fn drop(&mut self) {
            let _ = self.stop.send(());
            // Join the listener and all in-flight replies, including cancelled requests.
            if let Some(task) = self.task.take() {
                let result = task.join();
                if !std::thread::panicking() { result.unwrap(); }
            }
        }
    }

    /// The test owns the service separately from the optional log of requests.
    fn service(status: u16, body: String, delay_ms: u64) -> (MockService, std::sync::mpsc::Receiver<String>) {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        listener.set_nonblocking(true).unwrap();
        let (stop, stopped) = std::sync::mpsc::channel();
        let (tx, rx) = std::sync::mpsc::channel();
        let kind = if body.starts_with('{') { "application/json" } else { "text/plain; charset=utf-8" };
        let reply = format!("HTTP/1.1 {status} X\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
        let task = std::thread::spawn(move || {
            std::thread::scope(|scope| loop {
                let mut stream = match listener.accept() {
                    Ok((stream, _)) => stream,
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        if stopped.recv_timeout(Duration::from_millis(2)).is_ok() { break; }
                        continue;
                    }
                    Err(e) => panic!("loopback listener: {e}"),
                };
                let (reply, tx) = (&reply, &tx);
                scope.spawn(move || {
                    stream.set_nonblocking(false).unwrap();
                    stream.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
                    stream.set_write_timeout(Some(Duration::from_secs(2))).unwrap();
                    let (mut request, mut buf) = (Vec::new(), [0u8; 65_536]);
                    loop {
                        let text = String::from_utf8_lossy(&request).into_owned();
                        if let Some((head, _)) = text.split_once("\r\n\r\n") {
                            let length: usize = head.to_lowercase().split("content-length: ").nth(1)
                                .and_then(|s| s.lines().next()?.trim().parse().ok()).unwrap_or(0);
                            if request.len() >= head.len() + 4 + length { break; }
                        }
                        match stream.read(&mut buf) { Ok(n) if n > 0 => request.extend_from_slice(&buf[..n]), _ => break }
                    }
                    let _ = tx.send(String::from_utf8_lossy(&request).into_owned());
                    std::thread::sleep(Duration::from_millis(delay_ms));
                    let _ = stream.write_all(reply.as_bytes());
                });
            });
        });
        (MockService { port, stop, task: Some(task) }, rx)
    }

    #[test]
    fn dropping_a_mock_service_closes_its_request_log() {
        let (server, requests) = service(200, "ok".into(), 0);
        drop(server);
        assert_eq!(requests.try_recv(), Err(std::sync::mpsc::TryRecvError::Disconnected));
    }

    fn chat(status: u16, text: &str, delay_ms: u64) -> (MockService, std::sync::mpsc::Receiver<String>) {
        let body = serde_json::json!({ "choices": [{ "message": { "content": text }, "finish_reason": "stop" }] });
        service(status, body.to_string(), delay_ms)
    }

    fn shortcut_state(speech: &MockService, language: Option<&MockService>) -> AppState {
        let mut state = preview_state();
        state.history.clear();
        state.store.lock().unwrap().history.clear();
        state.sandbox_text.clear();
        state.settings.asr_mode = ASREngineMode::LocalQwenHTTP;
        state.settings.local_qwen_url = format!("http://127.0.0.1:{}", speech.port);
        state.settings.commit_style = CommitStyle::DirectWithUndo;
        state.settings.ai_polish_enabled = false;
        state.settings.select_rewrite_preset("custom");
        let mut config = state.settings.rewrite_config(Some("custom"));
        config.endpoint = language.map(|p| format!("http://127.0.0.1:{}/v1/chat/completions", p.port)).unwrap_or_default();
        config.model = "test".into();
        state.settings.set_rewrite_config(config, Some("custom"));
        state.persist_settings();
        state
    }

    /// Everything the shortcut does except open the microphone.
    fn dictate(state: &mut AppState, action: Option<DictationAction>, focus: Option<FocusSnapshot>) {
        let path = std::env::temp_dir().join(format!("rec-{}.wav", Uuid::new_v4()));
        std::fs::write(&path, vec![0u8; 32_044]).unwrap();
        let sandbox = focus.is_none();
        let bundle = focus.as_ref().map(|f| f.target.bundle_id.clone());
        state.locked_focus = focus;
        state.recording_in_sandbox = sandbox;
        state.recording_action = action;
        state.recording_commit_style = Some(state.settings.commit_style);
        let destination = AudioDestination::resolve(&state.settings, bundle.as_deref());
        state.start_transcription(path, 1000, sandbox, destination, true);
    }

    #[track_caller]
    fn wait(state: &mut AppState, done: impl Fn(&AppState) -> bool) {
        let start = Instant::now();
        while !done(state) {
            assert!(start.elapsed() < Duration::from_secs(4), "timed out in {:?}", state.hud_mode);
            std::thread::sleep(Duration::from_millis(15));
            state.drain_messages(&egui::Context::default());
        }
    }

    fn candidate(state: &AppState) -> Option<&CandidateSession> {
        if let HUDMode::Candidates { session, .. } = &state.hud_mode { Some(session) } else { None }
    }

    const ENGLISH: Option<DictationAction> = Some(DictationAction::Translate(qingyu_core::TranslationLanguage::English));
    const WARM: Option<DictationAction> = Some(DictationAction::Style(qingyu_core::RewriteToneStyle::Warm));

    #[test]
    fn window_context_does_not_change_recognition_or_polish_requests() {
        qingyu_core::CommonWords::install(include_bytes!("../../../../Sources/QingYuApp/Resources/common-words.txt"));
        let raw = "请发给林晨宇。";
        let (speech, audio) = service(200, raw.into(), 0);
        let (language, requests) = chat(200, raw, 0);
        let mut state = shortcut_state(&speech, Some(&language));
        let entries: Vec<_> = ["林辰宇", "林晨雨"].iter().map(|&name| {
            let mut e = LexiconEntry::new(name);
            e.category = qingyu_core::LexiconCategory::Custom;
            e
        }).collect();
        state.store.lock().unwrap().replace_entries(entries.clone());
        state.entries = entries.clone();
        state.settings.ai_polish_enabled = true;
        state.settings.rewrite_trigger_mode = qingyu_core::RewriteTriggerMode::Always;
        state.settings.rewrite_direct_timeout_seconds = 3.0;
        let marker = "WindowTextMustNotLeave";
        let mut messages = Vec::new();
        for name in ["", "林辰宇", "林晨雨"] {
            state.settings.use_window_context = !name.is_empty();
            state.persist_settings();
            state.sandbox_text.clear();
            let context = qingyu_core::SpellingContext::new(&entries, &format!("{marker}{name}"), "", "");
            let path = std::env::temp_dir().join(format!("rec-{}.wav", Uuid::new_v4()));
            std::fs::write(&path, vec![0u8; 32_044]).unwrap();
            state.recording_in_sandbox = true;
            state.recording_commit_style = Some(CommitStyle::DirectWithUndo);
            let dest = AudioDestination::resolve(&state.settings, None);
            state.transcribe_captured(path, 1000, true, dest, true, context);
            wait(&mut state, |s| !s.sandbox_text.is_empty());
            assert_eq!(state.sandbox_text, if name.is_empty() { raw.to_owned() } else { format!("请发给{name}。") });
            assert!(!state.last_polish_failed);
            assert!(!audio.try_recv().unwrap().contains(marker));
            let request = requests.try_recv().unwrap();
            assert!(!request.contains(marker));
            let body: serde_json::Value = serde_json::from_str(request.split_once("\r\n\r\n").unwrap().1).unwrap();
            assert!(body["messages"].is_array());
            messages.push(body["messages"].clone());
        }
        assert!(messages.iter().all(|m| m == &messages[0]));
        assert!(requests.try_recv().is_err() && audio.try_recv().is_err());
    }

    #[test]
    fn translation_is_inserted_and_the_ordinary_key_is_unchanged() {
        // Slower than the wait allowed for ordinary polish, which would have typed the original by then.
        let (language, requests) = chat(200, "See you on Monday.", 600);
        let (speech, _) = service(200, "嗯，我们周一见。".into(), 0);
        let mut state = shortcut_state(&speech, Some(&language));
        state.settings.rewrite_direct_timeout_seconds = 0.5;
        dictate(&mut state, None, None);
        wait(&mut state, |s| !s.sandbox_text.is_empty());
        assert_eq!(state.sandbox_text, "我们周一见。");
        assert!(requests.try_recv().is_err());

        state.sandbox_text.clear();
        state.settings.rewrite_tone_style = qingyu_core::RewriteToneStyle::Warm; // For ordinary polish only.
        dictate(&mut state, ENGLISH, None);
        wait(&mut state, |s| !s.sandbox_text.is_empty());
        assert_eq!(state.sandbox_text, "See you on Monday.");
        assert_eq!(state.history[0].final_text, "See you on Monday.");
        let sent = requests.try_recv().unwrap();
        assert!(sent.contains("翻译成英文") && !sent.contains("语气风格"));
        assert!(requests.try_recv().is_err(), "asked once");
    }

    #[test]
    fn a_style_shortcut_uses_its_style_once() {
        let (language, requests) = chat(200, "我们周一见哦，路上慢点。", 600);
        let (speech, _) = service(200, "嗯，我们周一见。".into(), 0);
        let mut state = shortcut_state(&speech, Some(&language));
        state.settings.rewrite_direct_timeout_seconds = 0.5;
        dictate(&mut state, WARM, None);
        wait(&mut state, |s| !s.sandbox_text.is_empty());
        assert_eq!(state.sandbox_text, "我们周一见哦，路上慢点。");
        let sent = requests.try_recv().unwrap();
        assert!(sent.contains("温暖亲和") && !sent.contains("翻译成"));
        assert_eq!(state.settings.rewrite_tone_style, qingyu_core::RewriteToneStyle::None, "the style belongs to this shortcut only");

        state.sandbox_text.clear();
        dictate(&mut state, None, None);
        wait(&mut state, |s| !s.sandbox_text.is_empty());
        assert_eq!(state.sandbox_text, "我们周一见。");
        assert!(requests.try_recv().is_err());
    }

    #[test]
    fn the_ordinary_key_translates_when_the_panel_says_so() {
        use qingyu_core::{DictationAction::{Translate, TranslateInStyle}, RewriteToneStyle::{self, Warm}, TranslationLanguage::English};
        let (language, requests) = chat(200, "See you on Monday, take care!", 600);
        let (speech, _) = service(200, "嗯，我们周一见。".into(), 0);
        let mut state = shortcut_state(&speech, Some(&language));
        state.settings.rewrite_direct_timeout_seconds = 0.5;
        assert!(!state.choose_everyday_translation(Some(English)));
        assert_eq!(state.everyday_action(""), Some(Translate(English)));
        assert!(!state.choose_everyday_tone(Warm) && state.settings.ai_polish_enabled, "a tone needs AI polish");
        assert_eq!(state.everyday_action(PRIVATE_APP), None, "nothing leaves a private app");
        let action = state.everyday_action("notepad.exe");
        assert_eq!(action, Some(TranslateInStyle(English, Warm)));
        dictate(&mut state, action, None);
        wait(&mut state, |s| !s.sandbox_text.is_empty());
        assert_eq!(state.sandbox_text, "See you on Monday, take care!");
        let sent = requests.try_recv().unwrap();
        assert!(sent.contains("英文") && sent.contains("温暖亲和"));
        assert!(requests.try_recv().is_err(), "one request does both");

        state.choose_everyday_tone(RewriteToneStyle::None);
        assert_eq!(state.store.lock().unwrap().settings.everyday_action(), Some(Translate(English)));
        state.choose_everyday_translation(None);
        assert_eq!(state.everyday_action(""), None);
    }

    #[test]
    fn the_panel_changes_nothing_without_a_service() {
        use qingyu_core::{RewriteToneStyle, TranslationLanguage::English};
        let (speech, _) = service(200, "x".into(), 0);
        let mut state = shortcut_state(&speech, None);
        state.settings.rewrite_tone_style = RewriteToneStyle::None;
        assert!(state.choose_everyday_translation(Some(English)) && state.settings.dictation_translation.is_none());
        assert!(state.choose_everyday_tone(RewriteToneStyle::Warm) && !state.settings.ai_polish_enabled);
        assert_eq!((state.settings.rewrite_tone_style, state.selected_tab), (RewriteToneStyle::None, AppTab::Engines));

        // The service went away later: say so before recording.
        state.settings.dictation_translation = Some(English);
        state.begin_recording(true, None, None);
        assert!(matches!(state.hud_mode, HUDMode::Error(_)) && !state.recorder.is_recording());
    }

    #[test]
    fn substantial_polish_is_inserted_and_recorded_once() {
        let raw = "嗯，周一九点见。";
        let reply = "我们周一上午 9 点在楼下咖啡馆见吧。出门前记得带上资料，有变化随时联系。";
        for action in [None, WARM] {
            let (language, requests) = chat(200, reply, 0);
            let (speech, _) = service(200, raw.into(), 0);
            let mut state = shortcut_state(&speech, Some(&language));
            state.settings.ai_polish_enabled = true;
            state.settings.rewrite_trigger_mode = qingyu_core::RewriteTriggerMode::Always;
            state.persist_settings();
            dictate(&mut state, action, None);
            wait(&mut state, |s| !s.sandbox_text.is_empty());
            assert_eq!(state.sandbox_text, reply);
            assert_eq!(state.history[0].raw_text, raw);
            assert_eq!(state.history[0].final_text, reply);
            assert!(!state.last_polish_failed && state.candidate_warning.is_none());
            assert!(requests.try_recv().is_ok() && requests.try_recv().is_err());
        }
    }

    #[test]
    fn a_failed_style_never_types_the_original() {
        for (status, text) in [(500, ""), (200, ""), (200, "。。。")] {
            let (speech, _) = service(200, "我们周一9点见。".into(), 0);
            let (language, _) = chat(status, text, 0);
            let mut state = shortcut_state(&speech, Some(&language));
            dictate(&mut state, WARM, None);
            wait(&mut state, |s| candidate(s).is_some());
            assert_ne!(candidate(&state).unwrap().primary_style, CandidateStyle::AiPolished);
            assert!(state.sandbox_text.is_empty() && state.history.is_empty() && state.candidate_warning.is_some());
        }
    }

    #[test]
    fn failed_translation_never_types_the_original() {
        for (status, text) in [(500, ""), (200, "我们周一见"), (200, "")] {
            let (speech, _) = service(200, "我们周一见。".into(), 0);
            let (language, _) = chat(status, text, 0);
            let mut state = shortcut_state(&speech, Some(&language));
            dictate(&mut state, ENGLISH, None);
            wait(&mut state, |s| candidate(s).is_some());
            let session = candidate(&state).unwrap();
            assert_eq!(session.edited_text, "我们周一见。");
            assert_ne!(session.primary_style, CandidateStyle::AiPolished);
            assert!(state.sandbox_text.is_empty() && state.history.is_empty() && state.candidate_warning.is_some());
        }
    }

    #[test]
    fn stopping_a_translation_shows_the_original_and_it_can_be_retried() {
        let (speech, _) = service(200, "我们周一见。".into(), 0);
        let (language, _) = chat(200, "See you on Monday.", 400);
        let mut state = shortcut_state(&speech, Some(&language));
        dictate(&mut state, ENGLISH, None);
        wait(&mut state, |s| matches!(s.hud_mode, HUDMode::Transcribing { is_polishing: true, .. }));
        state.cancel_transcription();
        assert_eq!(candidate(&state).unwrap().edited_text, "我们周一见。");
        assert!(state.sandbox_text.is_empty());
        state.trigger_manual_polish();
        wait(&mut state, |s| candidate(s).is_some_and(|c| c.primary_style == CandidateStyle::AiPolished));
        assert_eq!(candidate(&state).unwrap().edited_text, "See you on Monday.");
        state.switch_candidate_scene(SceneMode::Email);
        wait(&mut state, |s| candidate(s).is_some_and(|c| c.scene == SceneMode::Email));
        let session = candidate(&state).unwrap();
        assert_eq!((session.edited_text.as_str(), session.action), ("See you on Monday.", ENGLISH));
    }

    #[test]
    fn translation_that_cannot_work_is_refused_before_recording_and_private_text_stays_local() {
        let (speech, _) = service(200, "我们周一见。".into(), 0);
        let mut state = shortcut_state(&speech, None);
        state.begin_recording(true, None, ENGLISH);
        assert!(matches!(state.hud_mode, HUDMode::Error(_)) && !state.recorder.is_recording());

        let (language, requests) = chat(200, "See you on Monday.", 0);
        let mut state = shortcut_state(&speech, Some(&language));
        dictate(&mut state, ENGLISH, Some(FocusSnapshot {
            target: FocusTarget::new(100, PRIVATE_APP, "KeePass"),
            is_password: false, element_runtime_id: None, caret: None, hwnd: 1, is_elevated: false,
        }));
        wait(&mut state, |s| candidate(s).is_some());
        assert_eq!(candidate(&state).unwrap().edited_text, "我们周一见。");
        assert!(requests.try_recv().is_err());
    }

    #[test]
    fn an_earlier_dictation_is_still_translated_for_history() {
        let (speech, _) = service(200, "我们周一见。".into(), 200);
        let (language, _) = chat(200, "See you on Monday.", 0);
        let mut state = shortcut_state(&speech, Some(&language));
        dictate(&mut state, ENGLISH, None);
        press_hotkey_again(&mut state);
        state.recording_action = None; // The next dictation is an ordinary one.
        wait(&mut state, |s| !s.history.is_empty());
        assert_eq!(state.history[0].final_text, "See you on Monday.");
        assert!(state.finishing.is_empty() && matches!(state.hud_mode, HUDMode::Hidden));
    }

    #[test]
    fn next_dictation_never_loses_the_one_still_transcribing() {
        let mut state = preview_state();
        state.history.clear();
        state.store.lock().unwrap().history.clear();
        let (first, audio) = transcribing(&mut state, "rec-");
        press_hotkey_again(&mut state);
        assert!(state.is_dictation_busy(), "an update must wait for the earlier dictation");
        let session = state.build_showcase_session("上一段话", SceneMode::General, "Demo", 1);
        let expected = session.edited_text.clone();
        let injected = state.last_injection.is_some();
        finish(&mut state, first, &audio, Ok((session, false)));
        assert_eq!(state.history.first().map(|h| h.final_text.clone()), Some(expected));
        assert_eq!(state.last_injection.is_some(), injected, "undo must keep its own target");
        assert!(matches!(state.hud_mode, HUDMode::Hidden), "the new dictation keeps the HUD");
        assert!(!audio.exists() && !state.is_dictation_busy());

        // A failure keeps the audio, and a later retry uses the same service only.
        let (second, audio) = transcribing(&mut state, "rec-");
        press_hotkey_again(&mut state);
        finish(&mut state, second, &audio, Err(ASRError::Timeout(1.0)));
        assert_eq!(state.recovered_audio_files.len(), 1);
        let kept = state.recovered_audio_files[0].path.clone();
        assert!(kept.is_file() && !audio.exists());
        state.settings.asr_mode = ASREngineMode::OpenAI;
        state.recovered_audio_files[0].destination = None;
        state.retry_recovered_audio();
        assert_eq!(state.recovered_audio_files.len(), 1, "audio of unknown origin never goes online");
        state.delete_recovered_audio_files();
        assert!(!kept.exists());
    }

    #[test]
    fn long_empty_transcript_keeps_retry_audio() {
        let mut state = preview_state();
        let (id, audio) = transcribing(&mut state, "rec-");
        state.active_transcription_audio.as_mut().unwrap().1 = 45000;
        state.preserved_audio_duration_ms = 45000;
        std::fs::write(&audio, vec![1u8; 44 + 45 * 32000]).unwrap();
        finish(&mut state, id, &audio, Err(ASRError::EmptyTranscript));
        let kept = audio.is_file() || !state.recovered_audio_files.is_empty();
        state.shutdown();
        assert!(kept, "45-second recording lost on empty result");
    }

    #[test]
    fn background_save_failure_keeps_retry_audio() {
        let mut state = preview_state();
        state
            .store
            .lock()
            .unwrap()
            .unreadable_files
            .insert("history.json".into());
        let (id, audio) = transcribing(&mut state, "rec-");
        press_hotkey_again(&mut state);
        let session = state.build_showcase_session("尚未保存的模拟文本", SceneMode::General, "Demo", 1);
        finish(&mut state, id, &audio, Ok((session, false)));
        assert!(state.store.lock().unwrap().persistence_failures > 0);
        let kept = audio.is_file() || !state.recovered_audio_files.is_empty();
        state.shutdown();
        assert!(kept, "background audio removed even though history save failed");
    }

    #[test]
    fn private_dictation_is_kept_in_memory_only() {
        let mut state = preview_state();
        let before = state.history.len();
        let (id, audio) = transcribing(&mut state, "private-");
        press_hotkey_again(&mut state);
        let mut session = state.build_showcase_session("私密内容", SceneMode::General, "Demo", 1);
        session.is_private_app = true;
        let text = session.edited_text.clone();
        finish(&mut state, id, &audio, Ok((session, false)));
        assert_eq!(state.history.len(), before);
        let mut second = state.build_showcase_session("第二条", SceneMode::General, "Demo", 1);
        second.active_bundle_id = "new.private".to_string();
        state.settings.private_app_bundle_ids.push(second.active_bundle_id.clone());
        assert!(state.save_uninserted(&second, "第二条", String::new()));
        assert_eq!(state.history.len(), before);
        assert_eq!(state.unconfirmed_private_text.pop_front().map(|t| t.1), Some(text));
        assert_eq!(state.unconfirmed_private_text.front().unwrap().1, "第二条");
        assert!(state.is_dictation_busy(), "restarting would lose it");

        let (id, audio) = transcribing(&mut state, "private-");
        press_hotkey_again(&mut state);
        finish(&mut state, id, &audio, Err(ASRError::Timeout(1.0)));
        assert!(audio.is_file() && state.recovered_audio_files.len() == 1);
        state.shutdown();
        assert!(!audio.exists(), "private audio does not outlive the app");
    }

    #[test]
    fn unconfirmed_text_and_failed_audio_survive_the_next_dictation_and_quitting() {
        let mut state = preview_state();
        let mut session = state.build_showcase_session("还没上屏的话", SceneMode::General, "Demo", 1);
        session.audio_duration_ms = 900;
        session.edited_text = "手动改过的话".into();
        state.history.clear();
        state.store.lock().unwrap().history.clear();
        let before = state.history.len();
        state.recording_in_sandbox = false;
        state.hud_mode = HUDMode::Candidates { session: session.clone(), active_drawer: None, committed_once: false };
        press_hotkey_again(&mut state);
        assert_eq!(state.history.len(), before + 1);
        assert_eq!(state.history[0].final_text, "手动改过的话");

        // Typed sandbox text is still in its box, so it does not fill up History.
        session.audio_duration_ms = 0;
        session.target = None;
        state.recording_in_sandbox = true;
        state.hud_mode = HUDMode::Candidates { session, active_drawer: None, committed_once: false };
        press_hotkey_again(&mut state);
        assert_eq!(state.history.len(), before + 1);

        let (id, audio) = transcribing(&mut state, "rec-");
        finish(&mut state, id, &audio, Err(ASRError::Timeout(1.0)));
        assert_eq!(state.preserved_audio_path.as_ref(), Some(&audio));
        press_hotkey_again(&mut state);
        assert!(state.preserved_audio_path.is_none() && state.recovered_audio_files.len() == 1);
        let failed = state.recovered_audio_files[0].path.clone();
        let (_, running) = transcribing(&mut state, "rec-");
        state.shutdown();
        let running_kept = AudioRecorder::preserve_recording(&running.with_file_name(
            running.file_name().unwrap().to_str().unwrap().replace("rec-", "recovered-"))).unwrap();
        assert!(failed.is_file() && running_kept.is_file(), "quitting keeps speech for the next start");
        std::fs::remove_file(failed).unwrap();
        std::fs::remove_file(running_kept).unwrap();
    }

    #[test]
    fn interrupted_recording_asks_before_inserting_and_failed_saves_are_reported() {
        let mut state = preview_state();
        state.settings.commit_style = CommitStyle::DirectWithUndo;
        state.recording_commit_style = Some(CommitStyle::CandidateBar);
        state.interruption_notice = Some("断开".into());
        let session = state.build_showcase_session("说到一半", SceneMode::General, "Demo", 1);
        state.handle_transcription_session(session, false, false, false);
        assert!(matches!(state.hud_mode, HUDMode::Candidates { .. }));
        assert_eq!(state.candidate_warning.as_ref().map(|w| w.0.as_str()), Some("断开"));

        {
            let mut store = state.store.lock().unwrap();
            store.last_persistence_error = Some("磁盘已满".into());
            store.persistence_failures += 1;
        }
        state.show_banner("已保存", false);
        state.report_persistence_failure();
        assert_eq!(state.status_banner.as_ref().map(|b| b.0.as_str()), Some("磁盘已满"));
        state.show_banner("别的提示", false);
        state.report_persistence_failure();
        assert_eq!(state.status_banner.as_ref().map(|b| b.0.as_str()), Some("别的提示"), "reported once");
    }

    #[test]
    fn cancel_key_drops_pending_direct_insert_and_ignores_late_or_idle_events() {
        let mut state = preview_state();
        let session = state.build_showcase_session("不要上屏", SceneMode::General, "Demo", 1);
        state.pending_direct_polish = Some((session, true));
        state.hud_mode = HUDMode::Transcribing {
            engine_label: "test".into(), location: EngineLocation::Local, is_polishing: true,
        };
        state.sync_cancel_key();
        let id = state.active_request_id;
        let ctx = egui::Context::default();
        let count = state.history.len();
        let before = state.sandbox_text.clone();
        let polish_id = state.polish_request_id;
        state.tx.send(AppMsg::Hotkey(HotkeyEvent::CancelDictation(Uuid::new_v4()))).unwrap();
        state.drain_messages(&ctx);
        assert!(state.pending_direct_polish.is_some());
        state.tx.send(AppMsg::Hotkey(HotkeyEvent::CancelDictation(id))).unwrap();
        state.drain_messages(&ctx);
        assert!(state.pending_direct_polish.is_none() && state.armed_cancel.is_none());
        assert!(matches!(state.hud_mode, HUDMode::Hidden));
        assert_ne!(state.polish_request_id, polish_id);
        assert_eq!(state.history.len(), count);
        assert_eq!(state.sandbox_text, before);
        assert!(!state.can_cancel_dictation());
    }

    #[test]
    fn private_edits_do_not_learn_and_candidate_preference_wins() {
        let mut state = preview_state();
        state.settings.auto_learn_corrections = true;
        state.recording_commit_style = Some(CommitStyle::DirectWithUndo);
        state.settings.commit_style = CommitStyle::CandidateBar;
        let ordinary = state.build_showcase_session("明天见", SceneMode::General, "Demo", 1);
        state.handle_transcription_session(ordinary, true, false, false);
        assert!(matches!(state.hud_mode, HUDMode::Candidates { .. }));
        let mut session = state.build_showcase_session("轻羽", SceneMode::General, "Demo", 1);
        session.is_private_app = true;
        session.active_bundle_id = PRIVATE_APP.into();
        session.edits = vec![qingyu_core::TextEditItem::new("p", EditKind::Homophone,
            qingyu_core::EditRisk::High, "轻羽", "晴宇", "", false, None, true)];
        session.edited_text = ChineseFormatter::recompute_text(
            &session.raw_text, &session.edits, &state.settings, session.scene);
        state.handle_transcription_session(session, true, false, false);
        let before = state.store.lock().unwrap().entries.clone();
        state.toggle_edit("p");
        assert!(matches!(&state.hud_mode, HUDMode::Candidates { session, .. } if session.edits[0].applied));
        assert_eq!(state.store.lock().unwrap().entries, before);
        state.recording_in_sandbox = false;
        state.recording_commit_style = Some(CommitStyle::DirectWithUndo);
        state.simulate_raw_text("试写", SceneMode::General, false);
        assert!(state.recording_in_sandbox && state.recording_commit_style.is_none());
    }

    fn cloud_settings() -> AppSettings {
        let mut settings = AppSettings::default();
        settings.asr_mode = ASREngineMode::AliyunQwen;
        assert!(settings.is_private_app(PRIVATE_APP));
        settings
    }

    #[test]
    fn private_apps_are_always_transcribed_locally() {
        let settings = cloud_settings();
        let private = AudioDestination::resolve(&settings, Some("KeePass.exe"));
        assert_eq!(private.location, EngineLocation::Local);
        assert_eq!(private.mode, ASREngineMode::LocalQwenHTTP);

        let regular = AudioDestination::resolve(&settings, Some("notepad.exe"));
        assert_eq!(regular.location, EngineLocation::Cloud);
        assert_eq!(regular.mode, ASREngineMode::AliyunQwen);
        assert_eq!(AudioDestination::resolve(&settings, None), regular);
    }

    #[test]
    fn private_app_recording_is_not_mistaken_for_an_engine_switch() {
        // R3-BUG-3: cloud engine selected, dictating into a private app.
        let settings = cloud_settings();
        let recorded = AudioDestination::resolve(&settings, Some(PRIVATE_APP));
        assert!(recorded.permits(&AudioDestination::resolve(&settings, Some(PRIVATE_APP))));
    }

    #[test]
    fn audio_recorded_for_the_local_engine_never_goes_to_the_cloud() {
        let mut settings = AppSettings::default();
        settings.asr_mode = ASREngineMode::LocalQwenHTTP;
        let recorded = AudioDestination::resolve(&settings, Some("notepad.exe"));
        settings.asr_mode = ASREngineMode::AliyunQwen;
        assert!(!recorded.permits(&AudioDestination::resolve(&settings, Some("notepad.exe"))));

        // Same if the app is taken off the private list while recording.
        let settings = cloud_settings();
        let recorded = AudioDestination::resolve(&settings, Some(PRIVATE_APP));
        let mut changed = settings.clone();
        changed.private_app_bundle_ids.clear();
        assert!(!recorded.permits(&AudioDestination::resolve(&changed, Some(PRIVATE_APP))));
    }

    #[test]
    fn cloud_audio_may_stay_local_but_not_move_to_another_provider() {
        let mut settings = cloud_settings();
        let recorded = AudioDestination::resolve(&settings, None);
        assert!(recorded.permits(&recorded.clone()));
        settings.asr_mode = ASREngineMode::OpenAI;
        assert!(!recorded.permits(&AudioDestination::resolve(&settings, None)));
        settings.asr_mode = ASREngineMode::LocalQwenHTTP;
        assert!(recorded.permits(&AudioDestination::resolve(&settings, None)));
    }

    #[test]
    fn loopback_custom_engine_counts_as_local() {
        let mut settings = AppSettings::default();
        settings.asr_mode = ASREngineMode::OpenAICompatibleCloud;
        let mut cfg = settings.cloud_config(ASREngineMode::OpenAICompatibleCloud);
        cfg.endpoint = "http://127.0.0.1:9000/v1/audio/transcriptions".to_string();
        assert_eq!(extract_host(&cfg.endpoint).as_deref(), Some("127.0.0.1"));
        settings.set_cloud_config(ASREngineMode::OpenAICompatibleCloud, cfg);
        let dest = AudioDestination::resolve(&settings, None);
        assert_eq!(dest.location, EngineLocation::Local);
        assert_eq!(dest.mode, ASREngineMode::OpenAICompatibleCloud);
    }
}
