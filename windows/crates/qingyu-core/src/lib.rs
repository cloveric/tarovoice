pub mod asr;
pub mod cloud_asr;
pub mod cloud_client;
pub mod common_words;
pub mod dictation_action;
pub mod diff;
pub mod edit_learning;
pub mod focus_guard;
pub mod formatter;
pub mod history;
pub mod hud_position;
pub mod i18n;
mod i18n_windows;
pub mod key_handover;
pub mod learned;
mod lexicon_sync;
pub mod local_install;
pub mod models;
pub mod pinyin;
pub mod pipeline;
pub mod rewrite;
pub mod rewrite_presets;
pub mod rewrite_quality;
pub mod scene;
mod sound_alike;
pub mod store;
pub mod sync_engine;
pub mod sync_keys;
pub mod update_check;
mod word_judge;

pub use asr::{ASRClient, ASRClientFactory, ASRProvider, BoxFuture, LocalQwenASRClient};
pub use cloud_asr::{
    AliyunQwenASRClient, CloudASRSupport, DeepgramASRClient, GoogleCloudSTTASRClient,
    GoogleGeminiASRClient, OpenAICompatibleASRClient, VolcengineDoubaoASRClient, WavPcm16Info,
    MAX_AUDIO_BYTES,
};
pub use cloud_client::{
    CloudClient, CloudDevice, CloudEvents, CloudFailure, CloudLogin, CloudMember, CloudMembership, CloudMembershipSource, CloudNews, KeyAnswer,
    WaitingDevice,
};
pub use common_words::{CommonWords, WordKind};
pub use diff::{merging_toggle, DiffSegment, DiffSegmentKind, TextDiff};
pub use edit_learning::{edit_pairs, field_units, EditPair, EditResult, EditTracker};
pub use focus_guard::{FocusGuard, FocusTarget, InsertionDecision};
pub use formatter::{
    format_chinese_cardinal, parse_chinese_cardinal, ChineseFormatter, FormatOutput,
    NEGATION_TOKENS,
};
pub use hud_position::{HUDPosition, ScreenRect, DEFAULT_HUD_BOTTOM_MARGIN};
pub use i18n::{
    apply_windows_terminology, current_interface_language, resolved_interface_language,
    set_interface_language, set_system_languages, set_windows_terminology, translation_count, ui_text, ui_text_fmt,
    ui_text_fmt_for, ui_text_for, windows_terminology_enabled, InterfaceLanguage,
};
pub use learned::{LearnedCorrection, LearnedState, Learning, LexiconDoubt};
pub use local_install::{
    is_valid_model_dir, sense_voice_setup_prompt, setup_prompt, SENSE_VOICE_MODEL_URL, LocalASRInstallation, LOCAL_ASR_GUIDE_URL,
    MODEL_DOWNLOAD_URL, PARAFORMER_MODEL_URL, paraformer_setup_prompt, XASR_MODEL_URL, xasr_setup_prompt,
};
pub use models::{
    default_private_apps, has_query_or_userinfo, is_bundle_identifier, normalize_private_app_entry,
    private_app_display_order, redact_secrets, ASREngineMode, ASRError,
    ASRProviderKind, ASRResult, AppPalette, PearlColour, RecordingLook, AppSettings, AppearanceMode, AppliedReplacement, AssociationItem,
    AssociationRule, AssociationSource, CandidateItem, CandidateSession, CandidateStyle,
    CloudASRConfig, CommitStyle, ConflictSeverity, CorrectionHint, CorrectionReason,
    CredentialStorageMode, EditKind, EditRisk, EditSuggestion, EngineEndpoint, EngineHealth,
    EngineLocation, HistoryRecord, CustomHotkey, HotkeyPreset, HotkeyTriggerMode, ImportPreviewResult,
    ImportPreviewRow, ImportRowStatus, InMemorySecretStore, LexiconCategory, LexiconConflict,
    LexiconConflictKind, LexiconEntry, LexiconExportBundle, LocalServiceState, PunctuationStyle,
    ResolvedCloudCredentials, RewriteEngineMode, SceneMode, SecretResolution, SecretSlot,
    SecretStore, TerminalPaste, TextEditItem, UiPreferences, VolcengineAuthMode,
};
pub use pinyin::{MatchQuality, PinyinAnalysis, PinyinHelper};
pub use pipeline::{
    DictationPipeline, ProcessTextRequest, RuleSessionOptions, TranscribeRequest,
    MAX_AUTO_POLISH_CHARS,
};
pub use rewrite::{
    build_rewrite_messages, build_rewrite_messages_full, build_rewrite_messages_with_options,
    clean_model_output, mark_drop_temperature, mark_drop_thinking_patch, parse_extra_body,
    reset_thinking_patch_cache, rewrite_system_prompt, should_drop_temperature,
    should_drop_thinking_patch, LocalRuleRewriteProvider, OpenAICompatibleLLMRewriteProvider,
    RewriteError, RewriteProvider, RewriteResult, REWRITE_SYSTEM_PROMPT,
};
pub use rewrite_presets::{
    LocalLLMProbeResult, ResolvedLLMCredentials, RewriteIntensity, RewritePreset,
    RewritePresetCatalog, RewritePresetGroup, RewriteProbeSpec, RewriteProviderConfig,
    RewriteTestOutcome, RewriteTestSample, RewriteThresholdPreset, RewriteToneStyle,
    RewriteTriggerMode,
};
pub use scene::AppSceneDetector;
pub use store::{
    ImportApplyResult, JsonImportResult, LexiconStore, PendingDraft, StoreSnapshot, HISTORY_CAP,
};
pub use key_handover::{ask_for_key, Asking, KeyTrouble};
pub use sync_engine::{ClipShelf, CloudSession, SharedClip, SyncEngine, SyncHalt, SyncOutcome};
pub use sync_keys::{
    from_base64_url, seal_for, to_base64_url, AccountKey, KeyRequest, SignInProvider, SyncCollection, SyncDevice, SyncError,
    SyncPlatform, WebSignIn, WebSignInFailure,
};
pub use sound_alike::SoundHint;
pub use dictation_action::{DictationAction, DictationShortcut, TranslationLanguage};
pub use update_check::{
    check_latest_release, download_and_verify_asset, env_update_api_base, format_byte_size,
    is_loopback_http, parse_sha256_sums, sha256_hex, should_auto_check, ReleaseAsset, ReleaseInfo,
    SemVer, Sha256Hasher, UpdateCheckError, AUTO_CHECK_INTERVAL_SECS, DEFAULT_GITHUB_API_BASE,
    RELEASE_PAGE_URL, RELEASE_REPOSITORY,
};

#[cfg(test)]
mod auto_learn_tests;
#[cfg(test)]
mod fake_cloud;
#[cfg(test)]
mod sync_tests;
#[cfg(test)]
mod tests;
