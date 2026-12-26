use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use chrono::Utc;
use url::Url;
use uuid::Uuid;

use crate::asr::{ASRClient, ASRClientFactory};
use crate::cloud_asr::CloudASRSupport;
use crate::common_words::CommonWords;
use crate::dictation_action::DictationAction;
use crate::edit_learning::EditPair;
use crate::focus_guard::FocusTarget;
use crate::formatter::ChineseFormatter;
use crate::i18n::{ui_text, ui_text_fmt};
use crate::models::{
    ASREngineMode, ASRError, ASRResult, AppSettings, AssociationItem, CandidateSession,
    CandidateStyle, CloudASRConfig, CredentialStorageMode, EngineEndpoint, EngineLocation,
    InMemorySecretStore, ResolvedCloudCredentials, RewriteEngineMode, SceneMode, SecretStore,
    VolcengineAuthMode,
};
use crate::rewrite::{OpenAICompatibleLLMRewriteProvider, RewriteError, RewriteResult};
use crate::rewrite_presets::{
    ResolvedLLMCredentials, RewritePresetCatalog, RewriteProviderConfig, RewriteTriggerMode,
};
use crate::scene::AppSceneDetector;
use crate::store::LexiconStore;
use crate::word_judge;

/// Scheme, host and port of an online service. None for this computer.
pub(crate) fn online_origin(endpoint: &str) -> Option<Url> {
    let mut parts = endpoint.trim().splitn(4, '/');
    let origin = format!("{}/{}/{}/", parts.next()?, parts.next()?, parts.next()?);
    EngineEndpoint::parse_allowed(&origin).filter(|url| !EngineEndpoint::loopback(url))
}

pub const MAX_AUTO_POLISH_CHARS: usize = 1500;
pub const MIN_CHARS_FOR_DURATION_TRIGGER: usize = 12;

#[derive(Clone, Debug, Default)]
pub struct RuleSessionOptions {
    pub spelling_context: crate::SpellingContext,
    pub external_polished_text: Option<String>,
    pub rewrite_engine_label: Option<String>,
    pub llm_latency_ms: Option<i64>,
    pub is_polishing: bool,
    pub polish_rejected: bool,
    pub llm_status_note: Option<String>,
    pub session_id: Option<Uuid>,
    pub action: Option<DictationAction>,
}

#[derive(Clone, Debug)]
pub struct ProcessTextRequest {
    pub raw_text: String,
    pub audio_duration_ms: i64,
    pub asr_latency_ms: i64,
    pub asr_engine_label: String,
    pub engine_location: EngineLocation,
    pub active_app_name: String,
    pub active_bundle_id: String,
    pub target: Option<FocusTarget>,
    pub scene_override: Option<SceneMode>,
    pub local_rules_only: bool,
}

impl ProcessTextRequest {
    pub fn new(raw_text: impl Into<String>) -> Self {
        Self {
            raw_text: raw_text.into(),
            audio_duration_ms: 0,
            asr_latency_ms: 0,
            asr_engine_label: ui_text("本地模拟"),
            engine_location: EngineLocation::Simulated,
            active_app_name: ui_text("沙盒试写区"),
            active_bundle_id: "local.qingyu.sandbox".to_string(),
            target: None,
            scene_override: None,
            local_rules_only: false,
        }
    }
}

#[derive(Clone, Debug)]
pub struct TranscribeRequest<'a> {
    pub audio_file: &'a Path,
    pub audio_duration_ms: i64,
    pub active_app_name: String,
    pub active_bundle_id: String,
    pub target: Option<FocusTarget>,
    pub scene_override: Option<SceneMode>,
}

impl<'a> TranscribeRequest<'a> {
    pub fn new(audio_file: &'a Path) -> Self {
        Self {
            audio_file,
            audio_duration_ms: 0,
            active_app_name: ui_text("沙盒试写区"),
            active_bundle_id: "local.qingyu.sandbox".to_string(),
            target: None,
            scene_override: None,
        }
    }
}

pub struct DictationPipeline {
    store: Arc<Mutex<LexiconStore>>,
    keychain_store: Option<Arc<dyn SecretStore>>,
    session_store: Arc<InMemorySecretStore>,
    local_agent_enabled: AtomicBool,
}

impl DictationPipeline {
    pub fn new(
        store: Arc<Mutex<LexiconStore>>,
        keychain_store: Option<Arc<dyn SecretStore>>,
    ) -> Self {
        Self {
            store,
            keychain_store,
            session_store: Arc::new(InMemorySecretStore::new()),
            local_agent_enabled: AtomicBool::new(false),
        }
    }

    pub fn store(&self) -> &Arc<Mutex<LexiconStore>> {
        &self.store
    }

    pub fn session_store(&self) -> &Arc<InMemorySecretStore> {
        &self.session_store
    }

    pub fn keychain_store(&self) -> Option<&Arc<dyn SecretStore>> {
        self.keychain_store.as_ref()
    }

    pub fn local_agent_enabled(&self) -> bool {
        self.local_agent_enabled.load(Ordering::Relaxed)
    }

    pub fn set_local_agent_enabled(&self, enabled: bool) {
        self.local_agent_enabled.store(enabled, Ordering::Relaxed);
    }

    pub fn is_private_app(&self, bundle_id: &str) -> bool {
        let guard = self.store.lock().expect("store lock");
        guard.settings.is_private_app(bundle_id)
    }

    pub fn resolve_credentials(
        &self,
        mode: ASREngineMode,
        config_override: Option<&CloudASRConfig>,
        metadata_only: bool,
    ) -> ResolvedCloudCredentials {
        let (cfg, matches_endpoint) = {
            let guard = self.store.lock().expect("store lock");
            let cfg = config_override
                .cloned()
                .unwrap_or_else(|| guard.settings.cloud_config(mode));
            let matches = guard.settings.credential_matches_endpoint(mode, &cfg);
            (cfg, matches)
        };
        if !matches_endpoint {
            return ResolvedCloudCredentials::missing(ui_text("请为当前自定义接口单独保存密钥"));
        }
        let needs_pair =
            mode == ASREngineMode::VolcengineDoubao && cfg.volc_auth_mode == VolcengineAuthMode::AppKeyPair;
        match cfg.credential_mode {
            CredentialStorageMode::Environment => {
                let p_name = cfg.api_key_env_var.trim();
                let s_name = cfg.secondary_key_env_var.trim();
                let p = if p_name.is_empty() {
                    None
                } else {
                    std::env::var(p_name).ok()
                };
                let s = if !needs_pair || s_name.is_empty() {
                    None
                } else {
                    std::env::var(s_name).ok()
                };
                let has_p = p.as_deref().is_some_and(|v| !v.trim().is_empty());
                let has_s = s.as_deref().is_some_and(|v| !v.trim().is_empty());
                ResolvedCloudCredentials::new(
                    if metadata_only { None } else { p },
                    if metadata_only { None } else { s },
                    Some(has_p),
                    Some(has_s),
                    if p_name.is_empty() {
                        ui_text("环境变量")
                    } else {
                        ui_text_fmt("环境变量 {0}", &[p_name])
                    },
                    if p_name.is_empty() {
                        ui_text("请填写环境变量名")
                    } else {
                        ui_text_fmt("未检测到环境变量 {0}", &[p_name])
                    },
                )
            }
            CredentialStorageMode::SessionOnly => {
                let has_p = self.session_store.has(mode, false);
                let has_s = needs_pair && self.session_store.has(mode, true);
                if metadata_only {
                    return ResolvedCloudCredentials::new(
                        None,
                        None,
                        Some(has_p),
                        Some(has_s),
                        cfg.credential_mode.title(),
                        ui_text("请在「识别与润色」中粘贴并保存 API Key"),
                    );
                }
                ResolvedCloudCredentials::new(
                    self.session_store.get(mode, false),
                    if needs_pair {
                        self.session_store.get(mode, true)
                    } else {
                        None
                    },
                    None,
                    None,
                    cfg.credential_mode.title(),
                    ui_text("请在「识别与润色」中粘贴并保存 API Key"),
                )
            }
            CredentialStorageMode::Keychain => {
                let Some(ref backend) = self.keychain_store else {
                    if metadata_only {
                        return ResolvedCloudCredentials::default();
                    }
                    let fallback_env = if cfg.api_key_env_var.is_empty() {
                        ui_text("对应 API Key")
                    } else {
                        cfg.api_key_env_var.clone()
                    };
                    return ResolvedCloudCredentials::new(
                        None,
                        None,
                        Some(false),
                        Some(false),
                        cfg.credential_mode.title(),
                        ui_text_fmt(
                            "当前环境无法读取应用密钥库，请在设置中切换为环境变量 {0}",
                            &[&fallback_env],
                        ),
                    );
                };
                if metadata_only {
                    return ResolvedCloudCredentials::new(
                        None,
                        None,
                        Some(backend.has(mode, false)),
                        Some(needs_pair && backend.has(mode, true)),
                        cfg.credential_mode.title(),
                        ui_text("请在「识别与润色」中粘贴并保存 API Key"),
                    );
                }
                ResolvedCloudCredentials::new(
                    backend.get(mode, false),
                    if needs_pair {
                        backend.get(mode, true)
                    } else {
                        None
                    },
                    None,
                    None,
                    cfg.credential_mode.title(),
                    ui_text("请在「识别与润色」中粘贴并保存 API Key"),
                )
            }
        }
    }

    pub fn make_asr_client(
        &self,
        bundle_id: Option<&str>,
        mode_override: Option<ASREngineMode>,
        metadata_only: bool,
    ) -> ASRClient {
        let settings = self.store.lock().expect("store lock").settings.clone();
        let is_private = bundle_id.is_some_and(|b| settings.is_private_app(b));
        let mode = if is_private {
            ASREngineMode::LocalQwenHTTP
        } else {
            mode_override.unwrap_or(settings.asr_mode)
        };
        let agent = self.local_agent_enabled();
        if mode == ASREngineMode::LocalQwenHTTP {
            return ASRClientFactory::build(
                &settings,
                mode,
                ResolvedCloudCredentials::default(),
                agent,
            );
        }
        let cfg = settings.cloud_config(mode);
        let allowed = settings.is_upload_consented(mode);
        let local_custom = mode == ASREngineMode::OpenAICompatibleCloud
            && EngineEndpoint::parse_config_endpoint(&cfg.endpoint)
                .is_some_and(|u| EngineEndpoint::loopback(&u));
        let creds = if allowed && mode.accepts_endpoint(&cfg.endpoint) && !local_custom {
            self.resolve_credentials(mode, Some(&cfg), metadata_only)
        } else {
            ResolvedCloudCredentials::default()
        };
        ASRClientFactory::build(&settings, mode, creds, agent)
    }

    pub fn resolve_llm_credentials(
        &self,
        preset_id: Option<&str>,
        config_override: Option<&RewriteProviderConfig>,
        metadata_only: bool,
    ) -> ResolvedLLMCredentials {
        let (id, cfg, can_reuse) = {
            let guard = self.store.lock().expect("store lock");
            let id = preset_id
                .unwrap_or(&guard.settings.rewrite_preset_id)
                .to_string();
            let cfg = config_override
                .cloned()
                .unwrap_or_else(|| guard.settings.rewrite_config(Some(&id)));
            let can_reuse = guard.settings.can_reuse_speech_key(Some(&id), Some(&cfg));
            (id, cfg, can_reuse)
        };
        let preset = RewritePresetCatalog::shared().preset(&id);
        if {
            let raw = cfg.endpoint.trim();
            let ep = if raw.is_empty() { preset.endpoint.trim() } else { raw };
            EngineEndpoint::parse_allowed(ep)
                .map(|u| EngineEndpoint::loopback(&u))
                .unwrap_or_else(|| cfg.is_loopback_endpoint())
        } {
            return ResolvedLLMCredentials {
                api_key: None,
                has_key: true,
                source_label: ui_text("本机免密钥"),
                missing_hint: String::new(),
            };
        }
        if cfg.reuse_asr_key {
            if let Some(asr_mode) = preset.reusable_asr().filter(|_| can_reuse) {
                let asr_creds = self.resolve_credentials(asr_mode, None, metadata_only);
                return ResolvedLLMCredentials {
                    api_key: if metadata_only { None } else { asr_creds.primary },
                    has_key: asr_creds.has_primary,
                    source_label: ui_text_fmt("复用 {0} Key", &[&asr_mode.short_title()]),
                    missing_hint: ui_text_fmt(
                        "尚未保存 {0} 语音识别 Key，请先配置或取消复用",
                        &[&asr_mode.short_title()],
                    ),
                };
            }
        }
        let id = cfg.account(&id);
        let short = preset.localized_short_title();
        match cfg.credential_mode {
            CredentialStorageMode::Environment => {
                let env_name = cfg.api_key_env_var.trim();
                let val = if env_name.is_empty() {
                    None
                } else {
                    std::env::var(env_name)
                        .ok()
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                };
                let has = val.is_some();
                ResolvedLLMCredentials {
                    api_key: if metadata_only { None } else { val },
                    has_key: has,
                    source_label: if env_name.is_empty() {
                        ui_text("环境变量")
                    } else {
                        ui_text_fmt("环境变量 {0}", &[env_name])
                    },
                    missing_hint: if env_name.is_empty() {
                        ui_text("请填写环境变量名")
                    } else {
                        ui_text_fmt("未检测到环境变量 {0}", &[env_name])
                    },
                }
            }
            CredentialStorageMode::SessionOnly => {
                let has = self.session_store.has_llm(&id);
                let val = if metadata_only {
                    None
                } else {
                    self.session_store.get_llm(&id)
                };
                ResolvedLLMCredentials {
                    api_key: val,
                    has_key: has,
                    source_label: cfg.credential_mode.title(),
                    missing_hint: ui_text_fmt(
                        "请在「识别与润色」粘贴并保存 {0} API Key",
                        &[&short],
                    ),
                }
            }
            CredentialStorageMode::Keychain => {
                let Some(ref backend) = self.keychain_store else {
                    return ResolvedLLMCredentials {
                        api_key: None,
                        has_key: false,
                        source_label: cfg.credential_mode.title(),
                        missing_hint: ui_text_fmt(
                            "请在「识别与润色」粘贴并保存 {0} API Key",
                            &[&short],
                        ),
                    };
                };
                let has = backend.has_llm(&id);
                let val = if metadata_only {
                    None
                } else {
                    backend.get_llm(&id)
                };
                ResolvedLLMCredentials {
                    api_key: val,
                    has_key: has,
                    source_label: cfg.credential_mode.title(),
                    missing_hint: ui_text_fmt(
                        "请在「识别与润色」粘贴并保存 {0} API Key",
                        &[&short],
                    ),
                }
            }
        }
    }

    pub fn is_rewrite_configured(
        &self,
        preset_id: Option<&str>,
        config_override: Option<&RewriteProviderConfig>,
    ) -> bool {
        let (id, cfg, ep) = {
            let guard = self.store.lock().expect("store lock");
            let id = preset_id
                .unwrap_or(&guard.settings.rewrite_preset_id)
                .to_string();
            let cfg = config_override
                .cloned()
                .unwrap_or_else(|| guard.settings.rewrite_config(Some(&id)));
            let ep = guard.settings.effective_rewrite_endpoint(Some(&id), Some(&cfg));
            (id, cfg, ep)
        };
        let ep = ep.trim();
        let model = cfg.model.trim();
        if ep.is_empty() || model.is_empty() {
            return false;
        }
        let Some(url) = EngineEndpoint::parse_allowed(ep) else {
            return false;
        };
        if EngineEndpoint::loopback(&url) {
            return true;
        }
        self.resolve_llm_credentials(Some(&id), Some(&cfg), true)
            .has_key
    }

    /// The online services this dictation may use: only those the user has authorised and configured.
    pub(crate) fn online_endpoints(&self, bundle_id: &str, requested: bool) -> (Option<String>, Option<String>) {
        let settings = self.store.lock().expect("store lock").settings.clone();
        if settings.is_private_app(bundle_id) {
            return (None, None);
        }
        let mode = settings.asr_mode;
        let cfg = settings.cloud_config(mode);
        let speech = mode.is_cloud()
            && settings.is_upload_consented(mode)
            && mode.accepts_endpoint(&cfg.endpoint)
            && self.resolve_credentials(mode, Some(&cfg), true).has_primary;
        let polish = (requested
            || settings.ai_polish_enabled
            || settings.rewrite_mode == RewriteEngineMode::OpenAICompatibleLLM)
            && self.is_rewrite_configured(None, None);
        (
            speech.then_some(cfg.endpoint),
            polish.then(|| settings.effective_rewrite_endpoint(None, None)),
        )
    }

    /// Call when recording starts. Opens the connections while the user is still speaking, so that
    /// the upload does not wait for DNS and TLS. The requests carry no audio, text, key or cookie,
    /// and a failure only means the usual connection setup later.
    pub async fn preconnect(&self, bundle_id: &str, requested: bool) {
        let (speech, polish) = self.online_endpoints(bundle_id, requested);
        let open = |endpoint: Option<String>, speech: bool| async move {
            let Some(origin) = endpoint.as_deref().and_then(online_origin) else { return };
            let client = if speech {
                CloudASRSupport::shared_client(false).ok()
            } else {
                crate::rewrite::shared_http_client(&origin).ok()
            };
            if let Some(client) = client {
                let _ = client.head(origin).timeout(Duration::from_secs(5)).send().await;
            }
        };
        tokio::join!(open(speech, true), open(polish, false));
    }

    pub fn make_openai_rewriter(
        &self,
        preset_id: Option<&str>,
        config_override: Option<&RewriteProviderConfig>,
        timeout: Duration,
    ) -> OpenAICompatibleLLMRewriteProvider {
        let (id, cfg, settings) = {
            let guard = self.store.lock().expect("store lock");
            let id = preset_id
                .unwrap_or(&guard.settings.rewrite_preset_id)
                .to_string();
            let cfg = config_override
                .cloned()
                .unwrap_or_else(|| guard.settings.rewrite_config(Some(&id)));
            (id, cfg, guard.settings.clone())
        };
        let preset = RewritePresetCatalog::shared().preset(&id).clone();
        let creds = self.resolve_llm_credentials(Some(&id), Some(&cfg), false);
        OpenAICompatibleLLMRewriteProvider::from_resolved(
            preset,
            cfg,
            creds.api_key,
            true,
            settings.private_app_bundle_ids.clone(),
            timeout,
        )
        .with_settings(settings)
    }

    pub fn effective_scene(
        &self,
        requested: Option<SceneMode>,
        active_app_name: &str,
        active_bundle_id: &str,
    ) -> SceneMode {
        let default_scene = self.store.lock().expect("store lock").settings.default_scene;
        let req = requested.unwrap_or(default_scene);
        if req == SceneMode::Auto {
            AppSceneDetector::detect(active_bundle_id, active_app_name)
        } else {
            req
        }
    }

    pub fn should_auto_polish(
        &self,
        raw_text: &str,
        scene: SceneMode,
        active_bundle_id: &str,
    ) -> bool {
        self.should_auto_polish_with_duration(raw_text, scene, active_bundle_id, 0)
    }

    pub fn should_auto_polish_with_duration(
        &self,
        raw_text: &str,
        scene: SceneMode,
        active_bundle_id: &str,
        audio_duration_ms: i64,
    ) -> bool {
        let (enabled, trigger_mode, min_chars, min_dur_secs, is_private) = {
            let guard = self.store.lock().expect("store lock");
            let s = &guard.settings;
            (
                s.ai_polish_enabled || s.rewrite_mode == RewriteEngineMode::OpenAICompatibleLLM,
                s.rewrite_trigger_mode,
                s.rewrite_min_chars,
                s.rewrite_min_duration_seconds,
                s.is_private_app(active_bundle_id),
            )
        };
        if !enabled || is_private || scene == SceneMode::Coding {
            return false;
        }
        let count = ChineseFormatter::effective_char_count(raw_text);
        if count > MAX_AUTO_POLISH_CHARS {
            return false;
        }
        let meets = match trigger_mode {
            RewriteTriggerMode::Always => count >= 1,
            RewriteTriggerMode::Chars => count >= min_chars,
            RewriteTriggerMode::Duration => {
                if audio_duration_ms > 0 {
                    count >= MIN_CHARS_FOR_DURATION_TRIGGER
                        && audio_duration_ms >= (min_dur_secs as i64) * 1000
                } else {
                    count >= MIN_CHARS_FOR_DURATION_TRIGGER.max((min_dur_secs as usize) * 4)
                }
            }
        };
        if !meets {
            return false;
        }
        self.is_rewrite_configured(None, None)
    }

    /// Asked for by pressing its key, so the switch and thresholds for automatic polish do not apply.
    pub fn should_run_action(&self, raw_text: &str, active_bundle_id: &str) -> bool {
        !self.is_private_app(active_bundle_id)
            && ChineseFormatter::effective_char_count(raw_text) > 0
            && self.is_rewrite_configured(None, None)
    }

    fn asr_destination_changed(old: &AppSettings, new: &AppSettings) -> bool {
        old.asr_mode != new.asr_mode
            || old.local_qwen_url != new.local_qwen_url
            || old.allow_external_audio_upload != new.allow_external_audio_upload
            || old.consented_cloud_providers != new.consented_cloud_providers
            || old.cloud_provider_configs != new.cloud_provider_configs
    }

    /// Runs ASR only (without waiting for LLM polish) so callers can build rule sessions immediately
    /// and apply bounded or background LLM polishing.
    pub async fn transcribe_audio_only(
        &self,
        audio_file: &Path,
        active_bundle_id: &str,
        target: Option<&FocusTarget>,
    ) -> Result<(ASRResult, bool), ASRError> {
        let effective_bundle_id = target
            .map(|t| t.bundle_id.as_str())
            .unwrap_or(active_bundle_id)
            .to_string();
        let client = self.make_asr_client(Some(&effective_bundle_id), None, false);
        // The word list stays on this computer. A cloud engine gets the recording and nothing else.
        let (initial_settings, words) = {
            let guard = self.store.lock().expect("store lock");
            let local = matches!(client, ASRClient::LocalQwen(_));
            (guard.settings.clone(), if local { guard.recognition_words() } else { Vec::new() })
        };
        let asr = client.transcribe(audio_file, &words, None).await?;
        let asr_changed = {
            let guard = self.store.lock().expect("store lock");
            Self::asr_destination_changed(&initial_settings, &guard.settings)
        };
        Ok((asr, asr_changed))
    }

    /// Transcribes `req.audio_file` with the resolved ASR engine, enforcing privacy-app
    /// local fallback and restricting `context_hints` strictly to `LocalQwenHTTP`.
    pub async fn transcribe_and_process(
        &self,
        req: TranscribeRequest<'_>,
    ) -> Result<CandidateSession, ASRError> {
        let (asr, asr_changed) = self
            .transcribe_audio_only(req.audio_file, &req.active_bundle_id, req.target.as_ref())
            .await?;
        let effective_bundle_id = req
            .target
            .as_ref()
            .map(|t| t.bundle_id.clone())
            .unwrap_or(req.active_bundle_id);
        Ok(self
            .process_text(ProcessTextRequest {
                raw_text: asr.text,
                audio_duration_ms: req.audio_duration_ms,
                asr_latency_ms: asr.latency_ms,
                asr_engine_label: asr.engine_label,
                engine_location: asr.location,
                active_app_name: req.active_app_name,
                active_bundle_id: effective_bundle_id,
                target: req.target,
                scene_override: req.scene_override,
                local_rules_only: asr_changed,
            })
            .await)
    }

    pub async fn run_llm_polish(
        &self,
        raw_text: &str,
        scene: SceneMode,
        active_bundle_id: &str,
        timeout: Duration,
        action: Option<DictationAction>,
    ) -> Result<Option<RewriteResult>, RewriteError> {
        let timeout = action.map_or(timeout, |_| timeout.max(DictationAction::timeout(raw_text)));
        if self.is_private_app(active_bundle_id) {
            return Ok(None);
        }
        let (settings, entries) = {
            let guard = self.store.lock().expect("store lock");
            (guard.settings.clone(), guard.entries.clone())
        };
        let raw_owned = raw_text.to_string();
        let (prepared, matched_terms, sound_hints) = tokio::task::spawn_blocking(move || {
            let endpoint = settings.effective_rewrite_endpoint(None, None);
            let local = EngineEndpoint::parse_allowed(&endpoint).is_some_and(|u| EngineEndpoint::loopback(&u));
            let (text, terms) = ChineseFormatter::prepare_for_destination(&raw_owned, &entries, &settings, scene, 10, local);
            // Code names a model may not second-guess.
            let hints = if scene == SceneMode::Coding { Vec::new() } else { ChineseFormatter::sound_hints(&text, &entries, &settings) };
            (text, terms, hints)
        })
        .await
        .expect("prepare_for_llm task");
        if prepared.is_empty() {
            return Ok(None);
        }
        let mut rewriter = self.make_openai_rewriter(None, None, timeout);
        rewriter.sound_hints = sound_hints;
        rewriter.translation = action.and_then(DictationAction::language);
        rewriter.translation_tone = action.and_then(DictationAction::tone);
        if let Some(tone) = action.and_then(DictationAction::tone) {
            rewriter.tone_style = tone;
        }
        rewriter
            .rewrite_with_timeout(&prepared, scene, &matched_terms, active_bundle_id, Some(timeout))
            .await
    }

    /// Every sentence goes to the polish model, short ones too, so words can be left to it.
    pub fn model_reads_dictations(&self) -> bool {
        let polishes = {
            let s = &self.store.lock().expect("store lock").settings;
            (s.ai_polish_enabled || s.rewrite_mode == RewriteEngineMode::OpenAICompatibleLLM)
                && s.rewrite_trigger_mode == RewriteTriggerMode::Always
        };
        polishes && self.is_rewrite_configured(None, None)
    }

    /// Sends the corrected words and nothing around them. Unchanged when the model does not answer.
    pub async fn judge(&self, pairs: Vec<EditPair>) -> Vec<EditPair> {
        let open: Vec<EditPair> = pairs.iter().filter(|p| !p.reverts).cloned().collect();
        let Some(words) = CommonWords::shared().filter(|_| !open.is_empty() && self.model_reads_dictations()) else {
            return pairs;
        };
        let timeout = Duration::from_secs(10);
        let reply = self.make_openai_rewriter(None, None, timeout).answer(word_judge::messages(&open), timeout).await;
        reply.ok().and_then(|r| word_judge::apply(&r, &pairs, words)).unwrap_or(pairs)
    }

    pub async fn build_rule_session(
        &self,
        req: ProcessTextRequest,
        opts: RuleSessionOptions,
    ) -> CandidateSession {
        let active_bundle_id = req
            .target
            .as_ref()
            .map(|t| t.bundle_id.clone())
            .unwrap_or(req.active_bundle_id);
        let (settings, entries, rules, history) = {
            let guard = self.store.lock().expect("store lock");
            let private = guard.settings.is_private_app(&active_bundle_id);
            (
                guard.settings.clone(),
                guard.entries.clone(),
                guard.associations.clone(),
                if private {
                    Vec::new()
                } else {
                    guard.history.clone()
                },
            )
        };
        let effective_scene =
            self.effective_scene(req.scene_override, &req.active_app_name, &active_bundle_id);
        let private_app = settings.is_private_app(&active_bundle_id);
        let effective_external = if private_app {
            None
        } else {
            opts.external_polished_text
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        };

        let start = Instant::now();
        let raw_clone = req.raw_text.clone();
        let settings_clone = settings.clone();
        let ext_clone = effective_external.clone();
        let spelling_context = if !private_app && settings.use_window_context && settings.fix_sound_alikes
            && opts.action.and_then(DictationAction::language).is_none() {
            opts.spelling_context
        } else { Default::default() };
        let context = spelling_context.clone();
        let (formatted, associations) = tokio::task::spawn_blocking(move || {
            let formatted = ChineseFormatter::format_with_context(
                &raw_clone,
                effective_scene,
                &settings_clone,
                &entries,
                ext_clone.as_deref(),
                opts.action,
                &context,
            );
            let associations = if settings_clone.enable_associations {
                ChineseFormatter::predict_associations(
                    &formatted.primary_text,
                    &rules,
                    &entries,
                    &history,
                    settings_clone.max_associations,
                )
            } else {
                Vec::new()
            };
            (formatted, associations)
        })
        .await
        .expect("formatter task");

        let rule_ms = (start.elapsed().as_millis() as i64).max(1);
        let selected_index = formatted
            .recommended_index
            .min(formatted.candidates.len().saturating_sub(1));
        let primary_style = formatted
            .candidates
            .first()
            .map(|c| c.style)
            .unwrap_or(if formatted.primary_text.is_empty() {
                CandidateStyle::Raw
            } else {
                formatted.primary_style
            });
        let rewrite_label = opts.rewrite_engine_label.unwrap_or_else(|| {
            if effective_external.is_some() {
                settings.active_rewrite_preset().localized_short_title()
            } else {
                ui_text("本地安全规则")
            }
        });

        CandidateSession {
            spelling_context,
            id: opts.session_id.unwrap_or_else(Uuid::new_v4),
            raw_text: req.raw_text,
            edited_text: formatted.primary_text,
            primary_style,
            has_manual_edits: false,
            audio_duration_ms: req.audio_duration_ms,
            asr_latency_ms: req.asr_latency_ms,
            polish_latency_ms: rule_ms,
            scene: effective_scene,
            active_app_name: req.active_app_name,
            active_bundle_id,
            target: req.target,
            is_private_app: private_app,
            candidates: formatted.candidates,
            edits: formatted.edits,
            diff_segments: formatted.diff_segments,
            applied_replacements: formatted.applied_replacements,
            corrections: formatted.corrections,
            associations,
            selected_index,
            asr_engine_label: req.asr_engine_label,
            engine_location: req.engine_location,
            rewrite_engine_label: rewrite_label,
            llm_latency_ms: opts.llm_latency_ms,
            is_polishing: opts.is_polishing,
            polish_rejected: opts.polish_rejected,
            cached_llm_polish: effective_external,
            llm_status_note: opts.llm_status_note,
            action: opts.action,
            created_at: Utc::now(),
        }
    }

    pub async fn process_text(&self, req: ProcessTextRequest) -> CandidateSession {
        let active_bundle_id = req
            .target
            .as_ref()
            .map(|t| t.bundle_id.clone())
            .unwrap_or_else(|| req.active_bundle_id.clone());
        let effective_scene =
            self.effective_scene(req.scene_override, &req.active_app_name, &active_bundle_id);
        let mut opts = RuleSessionOptions::default();

        if !req.local_rules_only
            && self.should_auto_polish_with_duration(
                &req.raw_text,
                effective_scene,
                &active_bundle_id,
                req.audio_duration_ms,
            )
        {
            match self
                .run_llm_polish(
                    &req.raw_text,
                    effective_scene,
                    &active_bundle_id,
                    Duration::from_secs(12),
                    None,
                )
                .await
            {
                Ok(Some(res)) => {
                    if res.bypassed_for_privacy {
                        opts.rewrite_engine_label = Some(res.engine_label);
                    } else if !res.text.is_empty() {
                        opts.external_polished_text = Some(res.text);
                        opts.rewrite_engine_label = Some(res.engine_label);
                        opts.llm_latency_ms = Some(res.latency_ms);
                    }
                }
                Ok(None) => {}
                Err(err) => {
                    let short = err.short_label();
                    opts.rewrite_engine_label = Some(ui_text_fmt("本地规则（{0}）", &[&short]));
                    opts.llm_status_note = Some(short);
                }
            }
        }
        self.build_rule_session(req, opts).await
    }

    /// Rebuilds a session for a new scene WITHOUT re-invoking the LLM (reuses cached polish text unless rejected).
    pub async fn rebuild_session(
        &self,
        session: &CandidateSession,
        new_scene: SceneMode,
    ) -> CandidateSession {
        self.build_rule_session(
            ProcessTextRequest {
                raw_text: session.raw_text.clone(),
                audio_duration_ms: session.audio_duration_ms,
                asr_latency_ms: session.asr_latency_ms,
                asr_engine_label: session.asr_engine_label.clone(),
                engine_location: session.engine_location,
                active_app_name: session.active_app_name.clone(),
                active_bundle_id: session.active_bundle_id.clone(),
                target: session.target.clone(),
                scene_override: Some(new_scene),
                local_rules_only: true,
            },
            RuleSessionOptions {
                spelling_context: session.spelling_context.clone(),
                external_polished_text: if session.polish_rejected {
                    None
                } else {
                    session.cached_llm_polish.clone()
                },
                rewrite_engine_label: Some(if session.polish_rejected {
                    ui_text("本地安全规则")
                } else {
                    session.rewrite_engine_label.clone()
                }),
                llm_latency_ms: if session.polish_rejected {
                    None
                } else {
                    session.llm_latency_ms
                },
                is_polishing: session.is_polishing,
                polish_rejected: session.polish_rejected,
                llm_status_note: session.llm_status_note.clone(),
                session_id: Some(session.id),
                action: session.action,
            },
        )
        .await
    }

    pub fn suggest_associations(&self, text: &str, is_private_app: bool) -> Vec<AssociationItem> {
        let guard = self.store.lock().expect("store lock");
        if !guard.settings.enable_associations {
            return Vec::new();
        }
        let history = if is_private_app {
            &[][..]
        } else {
            guard.history.as_slice()
        };
        ChineseFormatter::predict_associations(
            text,
            &guard.associations,
            &guard.entries,
            history,
            guard.settings.max_associations,
        )
    }
}
