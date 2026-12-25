use std::fs;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use reqwest::redirect::Policy;
use serde::Deserialize;
use serde_json::json;
use url::Url;

use crate::cloud_asr::{
    AliyunQwenASRClient, CloudASRSupport, DeepgramASRClient, GoogleCloudSTTASRClient,
    GoogleGeminiASRClient, OpenAICompatibleASRClient, VolcengineDoubaoASRClient, MAX_AUDIO_BYTES,
};
use crate::i18n::{ui_text, ui_text_fmt};
use crate::models::{
    ASREngineMode, ASRError, ASRResult, AppSettings, EngineEndpoint, EngineHealth, EngineLocation,
    LocalServiceState, ResolvedCloudCredentials,
};

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

pub trait ASRProvider: Send + Sync {
    fn display_name(&self) -> String;
    fn engine_location(&self) -> EngineLocation;
    fn is_local_qwen(&self) -> bool {
        false
    }
    fn check_health(&self) -> BoxFuture<'_, EngineHealth>;
    fn transcribe<'a>(
        &'a self,
        audio_file: &'a Path,
        context_hints: &'a [String],
        language: Option<&'a str>,
    ) -> BoxFuture<'a, Result<ASRResult, ASRError>>;
}

/// Concrete enum dispatching across all 9 ASR providers without dynamic dispatch overhead.
#[derive(Clone, Debug)]
pub enum ASRClient {
    LocalQwen(LocalQwenASRClient),
    AliyunQwen(AliyunQwenASRClient),
    VolcengineDoubao(VolcengineDoubaoASRClient),
    GoogleGemini(GoogleGeminiASRClient),
    GoogleCloudSTT(GoogleCloudSTTASRClient),
    Deepgram(DeepgramASRClient),
    OpenAICompatible(OpenAICompatibleASRClient),
}

impl ASRClient {
    pub fn display_name(&self) -> String {
        match self {
            Self::LocalQwen(c) => c.display_name(),
            Self::AliyunQwen(c) => c.display_name(),
            Self::VolcengineDoubao(c) => c.display_name(),
            Self::GoogleGemini(c) => c.display_name(),
            Self::GoogleCloudSTT(c) => c.display_name(),
            Self::Deepgram(c) => c.display_name(),
            Self::OpenAICompatible(c) => c.display_name(),
        }
    }

    pub fn engine_location(&self) -> EngineLocation {
        match self {
            Self::LocalQwen(_) => EngineLocation::Local,
            Self::AliyunQwen(_)
            | Self::VolcengineDoubao(_)
            | Self::GoogleGemini(_)
            | Self::GoogleCloudSTT(_)
            | Self::Deepgram(_) => EngineLocation::Cloud,
            Self::OpenAICompatible(c) => c.engine_location(),
        }
    }

    pub fn is_local_qwen(&self) -> bool {
        matches!(self, Self::LocalQwen(_))
    }

    pub async fn check_health(&self) -> EngineHealth {
        match self {
            Self::LocalQwen(c) => c.check_health().await,
            Self::AliyunQwen(c) => c.check_health().await,
            Self::VolcengineDoubao(c) => c.check_health().await,
            Self::GoogleGemini(c) => c.check_health().await,
            Self::GoogleCloudSTT(c) => c.check_health().await,
            Self::Deepgram(c) => c.check_health().await,
            Self::OpenAICompatible(c) => c.check_health().await,
        }
    }

    pub async fn transcribe(
        &self,
        audio_file: &Path,
        context_hints: &[String],
        language: Option<&str>,
    ) -> Result<ASRResult, ASRError> {
        match self {
            Self::LocalQwen(c) => c.transcribe(audio_file, context_hints, language).await,
            Self::AliyunQwen(c) => c.transcribe(audio_file, context_hints, language).await,
            Self::VolcengineDoubao(c) => c.transcribe(audio_file, context_hints, language).await,
            Self::GoogleGemini(c) => c.transcribe(audio_file, context_hints, language).await,
            Self::GoogleCloudSTT(c) => c.transcribe(audio_file, context_hints, language).await,
            Self::Deepgram(c) => c.transcribe(audio_file, context_hints, language).await,
            Self::OpenAICompatible(c) => c.transcribe(audio_file, context_hints, language).await,
        }
    }
}

impl ASRProvider for ASRClient {
    fn display_name(&self) -> String {
        ASRClient::display_name(self)
    }

    fn engine_location(&self) -> EngineLocation {
        ASRClient::engine_location(self)
    }

    fn is_local_qwen(&self) -> bool {
        ASRClient::is_local_qwen(self)
    }

    fn check_health(&self) -> BoxFuture<'_, EngineHealth> {
        Box::pin(ASRClient::check_health(self))
    }

    fn transcribe<'a>(
        &'a self,
        audio_file: &'a Path,
        context_hints: &'a [String],
        language: Option<&'a str>,
    ) -> BoxFuture<'a, Result<ASRResult, ASRError>> {
        Box::pin(ASRClient::transcribe(
            self,
            audio_file,
            context_hints,
            language,
        ))
    }
}

/// Shared local HTTP transport for Qwen3-ASR, SenseVoice, Paraformer and X-ASR (default `127.0.0.1:8412`,
/// resident fallback `127.0.0.1:18412`). Never sends audio outside literal loopback.
#[derive(Clone, Debug)]
pub struct LocalQwenASRClient {
    pub base_url: String,
    pub timeout_seconds: f64,
    local_agent_enabled: bool,
    allow_private_lan: bool,
    upload_audio_bytes: bool,
    resident_url: String,
    #[cfg(test)]
    treat_shared_as_default: bool,
}

#[derive(Deserialize)]
struct MobileCapabilitiesReply {
    service: Option<String>,
    ok: Option<bool>,
    state: Option<String>,
    model: Option<String>,
    detail: Option<String>,
}

#[derive(Deserialize)]
struct MobileTranscribeReply {
    ok: Option<bool>,
    text: Option<String>,
    model: Option<String>,
    error: Option<String>,
}

#[derive(Deserialize)]
struct HealthReply {
    preview: Option<String>,
    ok: Option<bool>,
    model: Option<String>,
    service: Option<String>,
    state: Option<String>,
}

#[derive(Deserialize)]
struct TaroBirdStatus {
    service: String,
    format: i64,
    exiting: Option<bool>,
    #[serde(rename = "modelPresent")]
    model_present: Option<bool>,
}

impl LocalQwenASRClient {
    pub const SHARED_ADDRESS: &'static str = "http://127.0.0.1:8412";
    pub const SENSE_VOICE_ADDRESS: &'static str = "http://127.0.0.1:18413";

    pub fn is_sense_voice_address(address: &str) -> bool {
        let address = address.trim();
        address.strip_suffix('/').unwrap_or(address) == Self::SENSE_VOICE_ADDRESS
    }

    pub const XASR_ADDRESS: &'static str = "http://127.0.0.1:18414";

    pub fn is_xasr_address(address: &str) -> bool {
        let address = address.trim();
        address.strip_suffix('/').unwrap_or(address) == Self::XASR_ADDRESS
    }

    pub const PARAFORMER_ADDRESS: &'static str = "http://127.0.0.1:18415";

    pub fn is_paraformer_address(address: &str) -> bool {
        let address = address.trim();
        address.strip_suffix('/').unwrap_or(address) == Self::PARAFORMER_ADDRESS
    }

    /// The model a preset port is reserved for. Another model there is a conflict, never a fallback.
    pub fn dedicated_name(address: &str) -> Option<&'static str> {
        if Self::is_xasr_address(address) {
            Some("X-ASR")
        } else if Self::is_paraformer_address(address) {
            Some("Paraformer")
        } else if Self::is_sense_voice_address(address) {
            Some("SenseVoice")
        } else {
            None
        }
    }

    /// Optional head start. Finalization always goes through /transcribe.
    pub async fn start_xasr_stream(&self, file: &Path) {
        self.stream_xasr(file, None).await;
    }

    pub async fn stream_xasr(&self, file: &Path, preview: Option<tokio::sync::watch::Sender<String>>) {
        let Ok(base) = self.validated_base_url() else { return };
        if !EngineEndpoint::loopback(&base) || self.should_use_multipart_upload(&base) {
            return;
        }
        let health = self.probe(&base, false).await;
        if !health.is_healthy || !health.is_xasr || !file.is_file() { return; }
        let Ok(client) = Self::shared_http_client(&base) else { return };
        let request = client.post(join_route(&base, "stream/start"))
            .json(&json!({"path": standardized_local_path(file)}));
        let Some(tx) = preview.filter(|_| health.supports_xasr_preview) else {
            let _ = request.timeout(Duration::from_secs(2)).send().await;
            return;
        };
        let Ok(mut response) = request.header("Accept", "application/x-ndjson").send().await else { return };
        if response.status() != 200 || response.headers().get("Content-Type")
            .and_then(|h| h.to_str().ok()).and_then(|s| s.split(';').next()) != Some("application/x-ndjson") {
            return;
        }
        #[derive(Deserialize)]
        struct Partial { text: String }
        let mut line = Vec::new();
        while let Ok(Some(chunk)) = response.chunk().await {
            for &byte in &chunk {
                if byte == b'\n' {
                    if let Ok(update) = serde_json::from_slice::<Partial>(&line) {
                        if tx.send(update.text).is_err() { return; }
                    }
                    line.clear();
                } else {
                    if line.len() >= 4096 { return; }
                    line.push(byte);
                }
            }
        }
    }

    pub const RESIDENT_ADDRESS: &'static str = "http://127.0.0.1:18412";

    pub fn is_default_address(address: &str) -> bool {
        let trimmed = address.trim();
        if trimmed.contains(['?', '#', '@']) || !EngineEndpoint::is_literal_loopback(trimmed) {
            return false;
        }
        let Ok(url) = Url::parse(trimmed) else {
            return false;
        };
        url.scheme() == "http"
            && url.host_str() == Some("127.0.0.1")
            && url.port() == Some(8412)
            && url.username().is_empty()
            && url.password().is_none()
            && url.query().is_none()
            && url.fragment().is_none()
            && (url.path().is_empty() || url.path() == "/")
    }

    pub fn new(
        base_url: impl Into<String>,
        timeout_seconds: f64,
        local_agent_enabled: bool,
    ) -> Self {
        let raw = base_url.into().trim().to_string();
        Self {
            local_agent_enabled: local_agent_enabled && Self::is_default_address(&raw),
            allow_private_lan: false,
            upload_audio_bytes: false,
            base_url: raw,
            timeout_seconds: timeout_seconds.max(3.0),
            resident_url: Self::RESIDENT_ADDRESS.to_string(),
            #[cfg(test)]
            treat_shared_as_default: false,
        }
    }

    /// Enables connecting to a private LAN / Tailscale local ASR host (for mobile clients).
    pub fn with_private_lan(mut self, allow: bool) -> Self {
        self.allow_private_lan = allow;
        self
    }

    /// Forces multipart WAV upload to POST /v1/transcribe instead of local path JSON.
    pub fn with_upload_audio_bytes(mut self, upload: bool) -> Self {
        self.upload_audio_bytes = upload;
        self
    }

    fn should_use_multipart_upload(&self, base: &Url) -> bool {
        self.upload_audio_bytes
            || (self.allow_private_lan && !EngineEndpoint::is_literal_loopback(base.as_str()))
    }

    pub fn default_client() -> Self {
        Self::new(Self::SHARED_ADDRESS, 25.0, false)
    }

    #[cfg(test)]
    pub(crate) fn with_test_resident(
        shared: impl Into<String>,
        resident: impl Into<String>,
        timeout_seconds: f64,
        local_agent_enabled: bool,
        treat_shared_as_default: bool,
    ) -> Self {
        Self {
            base_url: shared.into().trim().to_string(),
            timeout_seconds: timeout_seconds.max(1.0),
            local_agent_enabled,
            allow_private_lan: false,
            upload_audio_bytes: false,
            resident_url: resident.into().trim().to_string(),
            treat_shared_as_default,
        }
    }

    pub fn display_name(&self) -> String {
        Self::dedicated_name(&self.base_url).map_or_else(|| ui_text("本机 Qwen3-ASR 0.6B"), str::to_owned)
    }

    pub fn engine_location(&self) -> EngineLocation {
        EngineLocation::Local
    }

    fn is_default_shared(&self, url: &Url) -> bool {
        #[cfg(test)]
        if self.treat_shared_as_default {
            return true;
        }
        Self::is_default_address(url.as_str())
    }

    fn validated_base_url(&self) -> Result<Url, ASRError> {
        let trimmed = self.base_url.trim();
        let Ok(url) = Url::parse(trimmed) else {
            return Err(ASRError::InvalidEndpoint(trimmed.to_string()));
        };
        let Some(host) = url.host_str() else {
            return Err(ASRError::InvalidEndpoint(trimmed.to_string()));
        };
        let loopback_ok = EngineEndpoint::is_literal_loopback(trimmed) && EngineEndpoint::loopback(&url);
        let lan_ok = self.allow_private_lan && EngineEndpoint::private_lan(&url);
        if !loopback_ok && !lan_ok {
            return Err(ASRError::NonLoopbackLocalEndpoint(host.to_ascii_lowercase()));
        }
        let scheme_ok = if self.allow_private_lan {
            EngineEndpoint::allowed_for_mobile(&url)
        } else {
            EngineEndpoint::allowed(&url)
        };
        if !scheme_ok || trimmed.contains(['?', '#', '@']) {
            return Err(ASRError::InvalidEndpoint(trimmed.to_string()));
        }
        Ok(url)
    }

    // Windows loopback TCP connect() to a closed port stalls ~2 s before returning ECONNREFUSED.
    // Cap literal-IP loopback connects at 300 ms so probing 8412 before falling back to 18412
    // stays snappy, but give `localhost` 1 s because Windows often resolves it to `::1` before
    // `127.0.0.1` and hyper's Happy Eyeballs waits 300 ms before trying the second address.
    const LOOPBACK_IP_CONNECT_TIMEOUT: Duration = Duration::from_millis(300);
    const LOCALHOST_CONNECT_TIMEOUT: Duration = Duration::from_secs(1);
    const POOL_IDLE_TIMEOUT: Duration = Duration::from_secs(60);

    pub(crate) fn connect_timeout_for(base: &Url) -> Duration {
        if base
            .host_str()
            .is_some_and(|h| h.eq_ignore_ascii_case("localhost"))
        {
            Self::LOCALHOST_CONNECT_TIMEOUT
        } else {
            Self::LOOPBACK_IP_CONNECT_TIMEOUT
        }
    }

    fn shared_http_client(base: &Url) -> Result<&'static reqwest::Client, ASRError> {
        static IP_CLIENT: OnceLock<Result<reqwest::Client, String>> = OnceLock::new();
        static LOCALHOST_CLIENT: OnceLock<Result<reqwest::Client, String>> = OnceLock::new();
        let timeout = Self::connect_timeout_for(base);
        let slot = if timeout == Self::LOCALHOST_CONNECT_TIMEOUT {
            &LOCALHOST_CLIENT
        } else {
            &IP_CLIENT
        };
        slot.get_or_init(|| {
            reqwest::Client::builder()
                .connect_timeout(timeout)
                .pool_idle_timeout(Self::POOL_IDLE_TIMEOUT)
                .redirect(Policy::none())
                .no_proxy()
                .build()
                .map_err(|e| e.to_string())
        })
        .as_ref()
        .map_err(|e| ASRError::ServiceUnavailable(e.clone()))
    }

    async fn probe(&self, base: &Url, expect_agent: bool) -> EngineHealth {
        let start = Instant::now();
        let port = base
            .port()
            .unwrap_or_else(|| if base.scheme() == "https" { 443 } else { 80 });
        let port_str = port.to_string();
        let address = format!("{}:{port}", base.host_str().unwrap_or("127.0.0.1"));
        let elapsed = || start.elapsed().as_millis() as i64;
        let result = |state: LocalServiceState, title: String, detail: String| {
            EngineHealth::new(
                matches!(
                    state,
                    LocalServiceState::Shared | LocalServiceState::Resident
                ),
                EngineLocation::Local,
                title,
                detail,
                Some(elapsed()),
                Some(state),
            )
        };
        let conflict = || {
            result(
                LocalServiceState::Conflict,
                ui_text("端口冲突"),
                ui_text_fmt(
                    "{0} 已被其他服务占用或接口不兼容，请检查本机服务地址。",
                    &[&port_str],
                ),
            )
        };

        let Ok(client) = Self::shared_http_client(base) else {
            return result(
                LocalServiceState::Busy,
                ui_text("服务未响应"),
                ui_text_fmt("{0} 暂未响应，稍后自动重试。", &[&address]),
            );
        };
        let probe_timeout = Duration::from_secs_f64(self.timeout_seconds.min(5.0));

        if self.allow_private_lan && !expect_agent {
            let cap_url = join_route(base, "v1/capabilities");
            if let Ok(cap_resp) = client
                .get(cap_url)
                .timeout(probe_timeout)
                .header("Cache-Control", "no-cache")
                .send()
                .await
            {
                let cap_status = cap_resp.status().as_u16();
                if cap_status != 404 {
                    if let Ok(cap_bytes) = cap_resp.bytes().await {
                        if let Ok(cap) = serde_json::from_slice::<MobileCapabilitiesReply>(&cap_bytes) {
                            if cap.service.as_deref() == Some("tarovoice-mobile-bridge-v1") {
                                if cap_status == 200 && cap.ok == Some(true) {
                                    let model = cap
                                        .model
                                        .as_deref()
                                        .map(str::trim)
                                        .filter(|s| !s.is_empty())
                                        .unwrap_or("Qwen3-ASR");
                                    let mut health = result(
                                        LocalServiceState::Shared,
                                        ui_text("电脑算力已就绪"),
                                        format!("{model} · {address}"),
                                    );
                                    health.is_sense_voice = model.to_ascii_lowercase().contains("sensevoice");
                                    health.is_paraformer = model.to_ascii_lowercase().contains("paraformer");
                                    return health;
                                }
                                let detail = cap.detail.unwrap_or_else(|| ui_text_fmt("{0} 暂未就绪。", &[&address]));
                                let state = match cap.state.as_deref() {
                                    Some("offline") => LocalServiceState::Offline,
                                    Some("loading" | "starting") => LocalServiceState::Loading,
                                    Some("failed" | "error") => LocalServiceState::Failed,
                                    _ => LocalServiceState::Busy,
                                };
                                return result(state, ui_text("电脑服务未就绪"), detail);
                            }
                        }
                    }
                }
            }
        }

        let health_url = join_route(base, "health");
        let resp = match client
            .get(health_url)
            .timeout(probe_timeout)
            .header("Cache-Control", "no-cache")
            .send()
            .await
        {
            Ok(r) => r,
            Err(err) => {
                if err.is_connect() {
                    return result(
                        LocalServiceState::Offline,
                        ui_text("服务未启动"),
                        ui_text_fmt("未连接到 {0}", &[&address]),
                    );
                }
                return result(
                    LocalServiceState::Busy,
                    ui_text("服务未响应"),
                    ui_text_fmt("{0} 暂未响应，稍后自动重试。", &[&address]),
                );
            }
        };

        let status_code = resp.status().as_u16();
        let data = match resp.bytes().await {
            Ok(b) => b,
            Err(_) => {
                return result(
                    LocalServiceState::Busy,
                    ui_text("服务未响应"),
                    ui_text_fmt("{0} 暂未响应，稍后自动重试。", &[&address]),
                );
            }
        };

        let dedicated = Self::dedicated_name(base.as_str());
        if !expect_agent && dedicated.is_none()
            && status_code == 200
            && String::from_utf8_lossy(&data).trim() == "ok"
        {
            let status_url = join_route(base, "status");
            let status_resp = match client
                .get(status_url)
                .timeout(probe_timeout)
                .header("Cache-Control", "no-cache")
                .send()
                .await
            {
                Ok(r) => r,
                Err(_) => {
                    return result(
                        LocalServiceState::Busy,
                        ui_text("服务未响应"),
                        ui_text_fmt("{0} 暂时无法确认服务状态，稍后自动重试。", &[&address]),
                    );
                }
            };
            let code = status_resp.status().as_u16();
            if code >= 500 || code == 429 {
                return result(
                    LocalServiceState::Busy,
                    ui_text("服务未就绪"),
                    ui_text_fmt("{0} 暂未就绪，稍后自动重试。", &[&address]),
                );
            }
            let status_bytes = match status_resp.bytes().await {
                Ok(b) => b,
                Err(_) => {
                    return result(
                        LocalServiceState::Busy,
                        ui_text("服务未响应"),
                        ui_text_fmt("{0} 暂时无法确认服务状态，稍后自动重试。", &[&address]),
                    );
                }
            };
            let info = if code == 200 {
                serde_json::from_slice::<TaroBirdStatus>(&status_bytes)
                    .ok()
                    .filter(|i| i.service == "tarobot-qwen3-asr" && i.format == 1)
            } else {
                None
            };
            let Some(info) = info else {
                return result(
                    LocalServiceState::Conflict,
                    ui_text("服务待确认"),
                    ui_text_fmt("{0} 返回了 ok，但未能确认是 TaroBird 的千问服务。", &[&port_str]),
                );
            };
            if info.exiting == Some(true) {
                return result(
                    LocalServiceState::Loading,
                    ui_text("服务正在重启"),
                    ui_text("TaroBird 正在重启本机千问，稍后自动重试。"),
                );
            }
            if info.model_present == Some(false) {
                return result(
                    LocalServiceState::Failed,
                    ui_text("未找到模型"),
                    ui_text("请在 TaroBird 中检查本机千问模型。"),
                );
            }
            return result(
                LocalServiceState::Shared,
                ui_text("共用 TaroBird"),
                format!("TaroBird · Qwen3-ASR · {address}"),
            );
        }

        let reply = serde_json::from_slice::<HealthReply>(&data).ok();
        let is_agent = reply
            .as_ref()
            .and_then(|r| r.service.as_deref())
            == Some("qingyu-local-v1");
        if expect_agent && !is_agent {
            return conflict();
        }
        if status_code == 503 || status_code == 200 {
            if let Some(ref r) = reply {
                if r.ok == Some(false) || status_code == 503 {
                    return match r.state.as_deref() {
                        Some("failed" | "error") => result(
                            LocalServiceState::Failed,
                            ui_text("模型加载失败"),
                            ui_text("请核对本机模型和运行环境，修复后重新启动服务。"),
                        ),
                        Some("standby") => result(
                            LocalServiceState::Loading,
                            ui_text("正在切换服务"),
                            ui_text("清语正在等待已有服务，稍后自动重试。"),
                        ),
                        Some("loading" | "starting" | "warming") => result(
                            LocalServiceState::Loading,
                            ui_text("正在加载模型"),
                            ui_text("服务已启动，模型加载完成后会自动连接。"),
                        ),
                        _ => result(
                            LocalServiceState::Busy,
                            ui_text("服务未就绪"),
                            ui_text_fmt("{0} 暂未就绪，稍后自动重试。", &[&address]),
                        ),
                    };
                }
            }
        }
        if status_code >= 500 || status_code == 429 {
            let code_s = status_code.to_string();
            return result(
                LocalServiceState::Busy,
                ui_text("服务暂不可用"),
                ui_text_fmt("{0} 返回 HTTP {1}，请稍后重试。", &[&address, &code_s]),
            );
        }
        let Some(reply) = reply else {
            return conflict();
        };
        if status_code != 200 || reply.ok != Some(true) {
            return conflict();
        }
        let model = reply.model.as_deref().map(str::trim).unwrap_or("");
        if model.is_empty() {
            return result(
                LocalServiceState::Conflict,
                ui_text("服务待确认"),
                ui_text_fmt("{0} 未返回模型名称，请核对是否为本机语音服务。", &[&port_str]),
            );
        }
        let name = model.rsplit(['/', '\\']).next().unwrap_or(model);
        let model_lower = model.to_ascii_lowercase();
        let is_sense_voice = model_lower.replace(['-', '_'], "").contains("sensevoice");
        let shared_qwen = model_lower.contains("qwen") && model_lower.contains("asr");
        let xasr = reply.service.as_deref() == Some("qingyu-xasr-v1")
            && model_lower.replace(['-', '_'], "").starts_with("xasr");
        let is_paraformer = model_lower.contains("paraformer");
        let found = if xasr {
            Some("X-ASR")
        } else if is_paraformer {
            Some("Paraformer")
        } else if is_sense_voice {
            Some("SenseVoice")
        } else {
            None
        };
        if (dedicated.is_some() && dedicated != found)
            || (self.is_default_shared(base) && !is_agent && !shared_qwen && found.is_none())
        {
            return result(
                LocalServiceState::Conflict,
                ui_text("服务待确认"),
                ui_text_fmt("{0} 返回了其他模型，请检查服务地址或模型名称。", &[&port_str]),
            );
        }
        let mut health = result(
            if is_agent {
                LocalServiceState::Resident
            } else {
                LocalServiceState::Shared
            },
            if is_agent {
                ui_text("清语常驻中")
            } else {
                ui_text("本机已就绪")
            },
            format!("{name} · {address}"),
        );
        health.is_sense_voice = is_sense_voice;
        health.is_xasr = xasr;
        health.is_paraformer = is_paraformer;
        health.supports_xasr_preview = xasr && reply.preview.as_deref() == Some("ndjson-v1");
        health
    }

    pub async fn check_agent_port(&self) -> EngineHealth {
        let Ok(url) = Url::parse(&self.resident_url) else {
            return EngineHealth::new(
                false,
                EngineLocation::Local,
                ui_text("地址无效"),
                self.resident_url.clone(),
                None,
                Some(LocalServiceState::Failed),
            );
        };
        self.probe(&url, true).await
    }

    async fn resolve(&self, base: &Url) -> (Url, bool, EngineHealth) {
        let primary = self.probe(base, false).await;
        if !self.local_agent_enabled
            || !matches!(
                primary.local_state,
                Some(LocalServiceState::Offline | LocalServiceState::Conflict)
            )
        {
            return (base.clone(), false, primary);
        }
        let resident = Url::parse(&self.resident_url).expect("valid resident URL");
        let agent = self.probe(&resident, true).await;
        if primary.local_state == Some(LocalServiceState::Conflict) {
            if !agent.is_healthy {
                return (base.clone(), false, primary);
            }
            let mut available = agent;
            available.local_state = Some(LocalServiceState::ResidentWithConflict);
            available.title = ui_text("常驻可用 · 8412 冲突");
            available.detail = ui_text("8412 接口不兼容，已使用清语常驻服务 18412。");
            return (resident, true, available);
        }
        (resident, true, agent)
    }

    pub async fn check_health(&self) -> EngineHealth {
        match self.validated_base_url() {
            Ok(base) => self.resolve(&base).await.2,
            Err(err) => EngineHealth::new(
                false,
                EngineLocation::Local,
                ui_text("地址无效"),
                err.to_string(),
                None,
                Some(LocalServiceState::Failed),
            ),
        }
    }

    pub async fn transcribe(
        &self,
        audio_file: &Path,
        context_hints: &[String],
        _language: Option<&str>,
    ) -> Result<ASRResult, ASRError> {
        let meta = fs::metadata(audio_file)
            .map_err(|_| ASRError::MissingAudioFile(audio_file.display().to_string()))?;
        if !meta.is_file() {
            return Err(ASRError::MissingAudioFile(audio_file.display().to_string()));
        }
        let path_str = standardized_local_path(audio_file);

        let shared = self.validated_base_url()?;
        // Only the Qwen model reads a word list.
        let mut words: &[String] = &[];
        let (target, is_resident, label) = if self.local_agent_enabled
            || self.is_default_shared(&shared) || Self::dedicated_name(&self.base_url).is_some()
        {
            let (endpoint, is_res, status) = self.resolve(&shared).await;
            if !status.is_healthy {
                return Err(ASRError::ServiceUnavailable(status.detail));
            }
            if !status.is_sense_voice && !status.is_xasr && !status.is_paraformer {
                words = context_hints;
            }
            (endpoint, is_res, status.model_label())
        } else {
            (shared.clone(), false, None)
        };

        let timeout_secs = CloudASRSupport::effective_timeout(self.timeout_seconds, meta.len());
        if self.should_use_multipart_upload(&target) {
            if meta.len() as usize > MAX_AUDIO_BYTES {
                return Err(ASRError::AudioTooLarge(
                    meta.len() as usize / (1024 * 1024),
                    MAX_AUDIO_BYTES / (1024 * 1024),
                ));
            }
            return self
                .post_multipart_wav(audio_file, &target, timeout_secs, label)
                .await;
        }
        match self.post(&path_str, words, &target, timeout_secs, label).await {
            Ok(res) => Ok(res),
            Err(ASRError::ServerError(503, body))
                if body == "model not ready" && self.local_agent_enabled && is_resident =>
            {
                let status = self.probe(&shared, false).await;
                if status.local_state != Some(LocalServiceState::Shared) {
                    return Err(ASRError::ServiceUnavailable(status.detail));
                }
                self.post(&path_str, words, &shared, timeout_secs, status.model_label()).await
            }
            Err(err) => Err(err),
        }
    }

    async fn post_multipart_wav(
        &self,
        audio_file: &Path,
        base: &Url,
        timeout_secs: f64,
        label: Option<&'static str>,
    ) -> Result<ASRResult, ASRError> {
        let wav_bytes = fs::read(audio_file)
            .map_err(|_| ASRError::MissingAudioFile(audio_file.display().to_string()))?;
        if wav_bytes.is_empty() {
            return Err(ASRError::MissingAudioFile(audio_file.display().to_string()));
        }
        let client = Self::shared_http_client(base)?;
        let url = join_route(base, "v1/transcribe");
        let boundary = format!("TaroVoiceBoundary-{}", uuid::Uuid::new_v4().simple());
        let mut body = Vec::with_capacity(wav_bytes.len() + 256);
        body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        body.extend_from_slice(
            b"Content-Disposition: form-data; name=\"file\"; filename=\"audio.wav\"\r\n",
        );
        body.extend_from_slice(b"Content-Type: audio/wav\r\n\r\n");
        body.extend_from_slice(&wav_bytes);
        body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());

        let start = Instant::now();
        let resp = match client
            .post(url)
            .timeout(Duration::from_secs_f64(timeout_secs.max(30.0)))
            .header(
                "Content-Type",
                format!("multipart/form-data; boundary={boundary}"),
            )
            .body(body)
            .send()
            .await
        {
            Ok(r) => r,
            Err(err) => {
                if err.is_connect() {
                    let base_str = base.as_str().trim_end_matches('/');
                    return Err(ASRError::ServiceUnavailable(ui_text_fmt(
                        "无法连接电脑语音桥接服务 {0}，请确认电脑已启动移动端适配桥接",
                        &[base_str],
                    )));
                }
                if err.is_timeout() {
                    return Err(ASRError::Timeout(timeout_secs));
                }
                return Err(ASRError::ServiceUnavailable(err.to_string()));
            }
        };
        let latency = start.elapsed().as_millis() as i64;
        let status = resp.status().as_u16();
        let bytes = resp.bytes().await.map_err(|e| {
            if e.is_timeout() {
                ASRError::Timeout(timeout_secs)
            } else {
                ASRError::ServiceUnavailable(e.to_string())
            }
        })?;

        if let Ok(parsed) = serde_json::from_slice::<MobileTranscribeReply>(&bytes) {
            if status == 200 && parsed.ok != Some(false) {
                let text = parsed.text.unwrap_or_default().trim().to_string();
                if text.is_empty() {
                    return Err(ASRError::EmptyTranscript);
                }
                let model = parsed
                    .model
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(|m| ui_text_fmt("电脑 · {0}", &[m]))
                    .unwrap_or_else(|| label.map_or_else(|| ui_text("电脑 Qwen3-ASR 0.6B"), str::to_owned));
                return Ok(ASRResult::new(text, latency, model, EngineLocation::Local));
            }
            let err_text = parsed.error.unwrap_or_default();
            if err_text.to_ascii_lowercase().contains("empty transcript") || status == 422 {
                return Err(ASRError::EmptyTranscript);
            }
            return Err(ASRError::ServerError(
                i64::from(status),
                if err_text.is_empty() { format!("HTTP {status}") } else { err_text },
            ));
        }

        let body_str = String::from_utf8_lossy(&bytes).trim().to_string();
        if status == 200 {
            if body_str.is_empty() {
                return Err(ASRError::EmptyTranscript);
            }
            return Ok(ASRResult::new(
                body_str,
                latency,
                ui_text("电脑 Qwen3-ASR 0.6B"),
                EngineLocation::Local,
            ));
        }
        if body_str.to_ascii_lowercase().contains("empty transcript") || status == 422 {
            return Err(ASRError::EmptyTranscript);
        }
        Err(ASRError::ServerError(i64::from(status), body_str))
    }

    async fn post(&self, path: &str, words: &[String], base: &Url, timeout_secs: f64, label: Option<&'static str>) -> Result<ASRResult, ASRError> {
        let client = Self::shared_http_client(base)?;
        let url = join_route(base, "transcribe");
        let request = if words.is_empty() { json!({ "path": path }) } else { json!({ "path": path, "words": words }) };
        let start = Instant::now();
        let resp = match client
            .post(url)
            .timeout(Duration::from_secs_f64(timeout_secs))
            .header("Content-Type", "application/json")
            .json(&request)
            .send()
            .await
        {
            Ok(r) => r,
            Err(err) => {
                // Check is_connect before is_timeout so a 300 ms loopback connect_timeout reports
                // the service as unreachable rather than a full transcription timeout.
                if err.is_connect() {
                    let base_str = base.as_str().trim_end_matches('/');
                    return Err(ASRError::ServiceUnavailable(ui_text_fmt(
                        "无法连接 {0}，请确认本机语音服务正在运行",
                        &[base_str],
                    )));
                }
                if err.is_timeout() {
                    return Err(ASRError::Timeout(timeout_secs));
                }
                return Err(ASRError::ServiceUnavailable(err.to_string()));
            }
        };
        let latency = start.elapsed().as_millis() as i64;
        let status = resp.status().as_u16();
        // The service names the model that did the work. That wins over what the health check saw.
        let label = resp
            .headers()
            .get("X-ASR-Model")
            .and_then(|v| ["X-ASR", "Paraformer", "SenseVoice"].into_iter().find(|name| v == *name))
            .or(label)
            .or_else(|| Self::dedicated_name(base.as_str()));
        let content_type = resp
            .headers()
            .get("Content-Type")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.split(';').next())
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        let bytes = resp.bytes().await.map_err(|e| {
            if e.is_timeout() {
                ASRError::Timeout(timeout_secs)
            } else {
                ASRError::ServiceUnavailable(e.to_string())
            }
        })?;
        let mut body = String::from_utf8_lossy(&bytes).trim().to_string();

        if status == 200 {
            // The protocol is plain text. Never type another service's JSON or web page as speech.
            match content_type.as_str() {
                "text/html" => return Err(ASRError::InvalidResponse),
                "application/json" => {
                    body = serde_json::from_slice::<serde_json::Value>(&bytes)
                        .ok()
                        .and_then(|reply| Some(reply.get("text")?.as_str()?.trim().to_string()))
                        .ok_or(ASRError::InvalidResponse)?;
                }
                _ => {}
            }
            if body.is_empty() {
                return Err(ASRError::EmptyTranscript);
            }
            return Ok(ASRResult::new(
                body,
                latency,
                label.map_or_else(|| ui_text("本机 Qwen3-ASR 0.6B"), str::to_owned),
                EngineLocation::Local,
            ));
        }

        let lower = body.to_ascii_lowercase();
        if lower.contains("empty transcript")
            || (status == 422 && lower == "no speech recognized")
        {
            return Err(ASRError::EmptyTranscript);
        }
        Err(ASRError::ServerError(
            i64::from(status),
            if body.is_empty() {
                ui_text("无响应内容")
            } else {
                body
            },
        ))
    }
}

pub(crate) fn join_route(base: &Url, route: &str) -> Url {
    let mut s = base.as_str().trim_end_matches('/').to_string();
    s.push('/');
    s.push_str(route.trim_start_matches('/'));
    Url::parse(&s).unwrap_or_else(|_| base.clone())
}

fn standardized_local_path(path: &Path) -> String {
    let resolved: PathBuf = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let s = resolved.to_string_lossy().into_owned();
    if let Some(unc) = s.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{unc}")
    } else if let Some(plain) = s.strip_prefix(r"\\?\") {
        plain.to_string()
    } else {
        s
    }
}

/// Factory dispatching all 9 ASR providers from `AppSettings` and pre-resolved credentials.
pub struct ASRClientFactory;

impl ASRClientFactory {
    pub fn build(
        settings: &AppSettings,
        mode: ASREngineMode,
        credentials: ResolvedCloudCredentials,
        local_agent_enabled: bool,
    ) -> ASRClient {
        if mode == ASREngineMode::LocalQwenHTTP {
            return ASRClient::LocalQwen(LocalQwenASRClient::new(
                settings.local_qwen_url.clone(),
                settings.asr_timeout_seconds,
                local_agent_enabled,
            ));
        }
        let cfg = settings.cloud_config(mode);
        let allowed = settings.is_upload_consented(mode);
        let timeout = settings.asr_timeout_seconds;

        match mode {
            ASREngineMode::LocalQwenHTTP => unreachable!(),
            ASREngineMode::AliyunQwen => ASRClient::AliyunQwen(AliyunQwenASRClient::new(
                cfg.endpoint,
                cfg.model,
                cfg.language,
                cfg.enable_itn,
                credentials,
                allowed,
                timeout,
            )),
            ASREngineMode::VolcengineDoubao => ASRClient::VolcengineDoubao(
                VolcengineDoubaoASRClient::new(
                    cfg.endpoint,
                    cfg.resource_id,
                    cfg.volc_auth_mode,
                    cfg.enable_itn,
                    cfg.language,
                    credentials,
                    allowed,
                    timeout,
                )
                .with_enable_ddc(cfg.enable_ddc),
            ),
            ASREngineMode::GoogleGemini => ASRClient::GoogleGemini(GoogleGeminiASRClient::new(
                cfg.endpoint,
                cfg.model,
                cfg.language,
                credentials,
                allowed,
                timeout,
            )),
            ASREngineMode::GoogleCloudSTT => {
                ASRClient::GoogleCloudSTT(GoogleCloudSTTASRClient::new(
                    cfg.endpoint,
                    cfg.model,
                    cfg.language,
                    credentials,
                    allowed,
                    timeout,
                ))
            }
            ASREngineMode::Deepgram => ASRClient::Deepgram(DeepgramASRClient::new(
                cfg.endpoint,
                cfg.model,
                cfg.language,
                cfg.enable_itn,
                credentials,
                allowed,
                timeout,
            )),
            ASREngineMode::OpenAI | ASREngineMode::Groq => {
                ASRClient::OpenAICompatible(OpenAICompatibleASRClient::new(
                    cfg.endpoint,
                    cfg.model,
                    cfg.api_key_env_var,
                    allowed,
                    timeout,
                    mode.short_title(),
                    if cfg.language.trim().is_empty() {
                        None
                    } else {
                        Some(cfg.language)
                    },
                    Some(credentials),
                    false,
                    Some(mode),
                ))
            }
            ASREngineMode::OpenAICompatibleCloud => {
                ASRClient::OpenAICompatible(OpenAICompatibleASRClient::new(
                    cfg.endpoint,
                    cfg.model,
                    cfg.api_key_env_var,
                    allowed,
                    timeout,
                    mode.short_title(),
                    if cfg.language.trim().is_empty() {
                        None
                    } else {
                        Some(cfg.language)
                    },
                    Some(credentials),
                    true,
                    None,
                ))
            }
        }
    }
}
