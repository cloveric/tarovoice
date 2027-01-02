use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};

use chrono::{Duration, Utc};
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use url::Url;
use uuid::Uuid;

use crate::*;

static I18N_LOCK: RwLock<()> = RwLock::new(());

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(prefix: &str) -> Self {
        let path = std::env::temp_dir().join(format!("qingyu-core-{prefix}-{}", Uuid::new_v4()));
        fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn make_pcm16_wav(sample_rate: u32, channels: u16, pcm_bytes: &[u8]) -> Vec<u8> {
    let bits_per_sample: u16 = 16;
    let byte_rate = sample_rate * u32::from(channels) * u32::from(bits_per_sample) / 8;
    let block_align = channels * bits_per_sample / 8;
    let data_len = pcm_bytes.len() as u32;
    let riff_len = 36 + data_len;
    let mut out = Vec::with_capacity(44 + pcm_bytes.len());
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&riff_len.to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&channels.to_le_bytes());
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&byte_rate.to_le_bytes());
    out.extend_from_slice(&block_align.to_le_bytes());
    out.extend_from_slice(&bits_per_sample.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    out.extend_from_slice(pcm_bytes);
    out
}

#[derive(Clone, Debug)]
struct RecordedRequest {
    method: String,
    target: String,
    headers: HashMap<String, String>,
    body: Vec<u8>,
}

#[derive(Clone, Debug)]
struct MockResponse {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl MockResponse {
    fn text(status: u16, body: impl Into<String>) -> Self {
        Self {
            status,
            headers: vec![("Content-Type".to_string(), "text/plain; charset=utf-8".to_string())],
            body: body.into().into_bytes(),
        }
    }

    fn json(status: u16, value: serde_json::Value) -> Self {
        Self {
            status,
            headers: vec![("Content-Type".to_string(), "application/json".to_string())],
            body: serde_json::to_vec(&value).unwrap(),
        }
    }

    fn with_header(mut self, k: impl Into<String>, v: impl Into<String>) -> Self {
        self.headers.push((k.into(), v.into()));
        self
    }
}

async fn spawn_mock_server<F>(handler: F) -> (String, Arc<Mutex<Vec<RecordedRequest>>>)
where
    F: Fn(&RecordedRequest) -> MockResponse + Send + Sync + 'static,
{
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    let recorded = Arc::new(Mutex::new(Vec::new()));
    let recorded_bg = Arc::clone(&recorded);
    let handler = Arc::new(handler);

    tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                break;
            };
            let recorded_conn = Arc::clone(&recorded_bg);
            let handler_conn = Arc::clone(&handler);
            tokio::spawn(async move {
                let mut buf = Vec::new();
                let mut chunk = [0u8; 4096];
                let header_end;
                loop {
                    let Ok(n) = socket.read(&mut chunk).await else {
                        return;
                    };
                    if n == 0 {
                        return;
                    }
                    buf.extend_from_slice(&chunk[..n]);
                    if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        header_end = pos + 4;
                        break;
                    }
                }
                let header_text = String::from_utf8_lossy(&buf[..header_end]).into_owned();
                let mut lines = header_text.split("\r\n");
                let request_line = lines.next().unwrap_or("");
                let mut parts = request_line.split_whitespace();
                let method = parts.next().unwrap_or("").to_string();
                let target = parts.next().unwrap_or("").to_string();
                let mut headers = HashMap::new();
                let mut content_length = 0usize;
                for line in lines {
                    if let Some((k, v)) = line.split_once(':') {
                        let lk = k.trim().to_ascii_lowercase();
                        let val = v.trim().to_string();
                        if lk == "content-length" {
                            content_length = val.parse().unwrap_or(0);
                        }
                        headers.insert(lk, val);
                    }
                }
                while buf.len() < header_end + content_length {
                    let Ok(n) = socket.read(&mut chunk).await else {
                        return;
                    };
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&chunk[..n]);
                }
                let body = buf[header_end..buf.len().min(header_end + content_length)].to_vec();
                let req = RecordedRequest {
                    method,
                    target,
                    headers,
                    body,
                };
                recorded_conn.lock().unwrap().push(req.clone());
                let resp = handler_conn(&req);
                let mut wire = format!(
                    "HTTP/1.1 {} OK\r\nContent-Length: {}\r\nConnection: close\r\n",
                    resp.status,
                    resp.body.len()
                );
                for (k, v) in resp.headers {
                    wire.push_str(&format!("{k}: {v}\r\n"));
                }
                wire.push_str("\r\n");
                let _ = socket.write_all(wire.as_bytes()).await;
                let _ = socket.write_all(&resp.body).await;
                let _ = socket.shutdown().await;
            });
        }
    });

    (format!("http://127.0.0.1:{}", addr.port()), recorded)
}

async fn unused_loopback_url() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    format!("http://127.0.0.1:{port}")
}

// MARK: - i18n

#[test]
fn test_i18n_counts_and_lookups() {
    assert_eq!(translation_count(InterfaceLanguage::En), 1398);
    assert_eq!(translation_count(InterfaceLanguage::Ja), 1398);
    assert_eq!(ui_text_for("参考当前窗口", InterfaceLanguage::En, false), "Use window context");
    assert_eq!(ui_text_for("参考当前窗口", InterfaceLanguage::Ja, false), "現在のウインドウを参照");
    assert_eq!(ui_text_for("服务与安装", InterfaceLanguage::En, false), "Service & setup");
    assert_eq!(ui_text_for("服务与安装", InterfaceLanguage::Ja, false), "サービスと設定");
    assert_eq!(ui_text_for("心理咨询", InterfaceLanguage::En, false), "Counseling");
    assert_eq!(ui_text_for("心理咨询", InterfaceLanguage::Ja, false), "カウンセリング");
    assert_eq!(ui_text_for("AI 润色", InterfaceLanguage::ZhHans, false), "AI 润色");
    assert_eq!(ui_text_for("AI 润色", InterfaceLanguage::En, false), "AI polish");
    assert_eq!(ui_text_for("AI 润色", InterfaceLanguage::Ja, false), "AI 整形");
    assert_eq!(
        InterfaceLanguage::System.resolved_with(&["fr-FR", "ja-JP"]),
        InterfaceLanguage::Ja
    );
    assert_eq!(
        InterfaceLanguage::System.resolved_with(&["en_US.UTF-8"]),
        InterfaceLanguage::En
    );
    assert_eq!(
        InterfaceLanguage::System.resolved_with(&["de-DE"]),
        InterfaceLanguage::ZhHans
    );
}

#[test]
fn test_i18n_single_pass_interpolation_and_windows_terminology() {
    // Single-pass: `{1}` inside arg 0 must NOT be expanded to arg 1.
    assert_eq!(
        ui_text_fmt_for("a={0}, b={1}", &["{1}", "SECRET"], InterfaceLanguage::ZhHans, true),
        "a={1}, b=SECRET"
    );
    // Out-of-range placeholder stays literal.
    assert_eq!(
        ui_text_fmt_for("x={0} y={5}", &["ok"], InterfaceLanguage::ZhHans, true),
        "x=ok y={5}"
    );
    // Dictated argument containing "Mac" or "钥匙串" is NOT rewritten by terminology overlay.
    assert_eq!(
        ui_text_fmt_for("删除词条「{0}」，删除后可按 ⌘Z 撤销", &["Mac"], InterfaceLanguage::ZhHans, true),
        "删除词条「Mac」，删除后可按 Ctrl+Z 撤销"
    );
    // Raw vs Windows terminology overlay.
    assert_eq!(
        ui_text_for("Option + 空格键", InterfaceLanguage::En, false),
        "Option + Space"
    );
    assert_eq!(
        ui_text_for("Option + 空格键", InterfaceLanguage::En, true),
        "Alt + Space"
    );
    assert_eq!(
        ui_text_for("右 Option（长按）", InterfaceLanguage::ZhHans, true),
        "右 Alt（长按）"
    );
    assert_eq!(
        ui_text_for("右 Option（长按）", InterfaceLanguage::En, true),
        "Hold Right Alt"
    );
    assert_eq!(
        ui_text_for("钥匙串保存", InterfaceLanguage::ZhHans, true),
        "凭据管理器保存"
    );
    assert_eq!(
        ui_text_for("钥匙串保存", InterfaceLanguage::En, true),
        "Credential Manager"
    );
    assert_eq!(
        ui_text_for("钥匙串保存", InterfaceLanguage::Ja, true),
        "資格情報マネージャー"
    );
    assert_eq!(
        ui_text_for("打开辅助功能设置", InterfaceLanguage::ZhHans, true),
        "打开自动输入设置"
    );
    assert_eq!(
        ui_text_for("前往登录项", InterfaceLanguage::ZhHans, true),
        "前往开机启动"
    );
    assert_eq!(
        apply_windows_terminology("Light and dark modes follow macOS.", InterfaceLanguage::En),
        "Light and dark modes follow Windows."
    );
    assert_eq!(
        apply_windows_terminology("菜单栏图标", InterfaceLanguage::ZhHans),
        "系统托盘图标"
    );
    // Preserve `macOS` identifier while mapping standalone `Mac`.
    assert_eq!(
        apply_windows_terminology("在 macOS 和这台 Mac 上运行", InterfaceLanguage::ZhHans),
        "在 macOS 和这台电脑上运行"
    );
    assert_eq!(
        apply_windows_terminology("MacBook / Macro / Mac", InterfaceLanguage::ZhHans),
        "MacBook / Macro / 电脑"
    );
}

#[test]
fn test_i18n_global_state_toggle() {
    let _guard = I18N_LOCK.write().unwrap();
    let prev_lang = current_interface_language();
    let prev_win = windows_terminology_enabled();

    set_interface_language(InterfaceLanguage::En);
    assert_eq!(current_interface_language(), InterfaceLanguage::En);
    assert_eq!(resolved_interface_language(), InterfaceLanguage::En);
    set_windows_terminology(false);
    assert_eq!(ui_text("钥匙串保存"), "Keychain");
    set_windows_terminology(true);
    assert_eq!(ui_text("钥匙串保存"), "Credential Manager");

    set_interface_language(prev_lang);
    set_windows_terminology(prev_win);
}

// MARK: - Models & Security

#[test]
fn test_models_serde_round_trip_and_raw_values() {
    let expected_raw = [
        (ASREngineMode::LocalQwenHTTP, "localQwenHTTP"),
        (ASREngineMode::AliyunQwen, "aliyunQwen"),
        (ASREngineMode::VolcengineDoubao, "volcengineDoubao"),
        (ASREngineMode::GoogleGemini, "googleGemini"),
        (ASREngineMode::GoogleCloudSTT, "googleCloudSTT"),
        (ASREngineMode::OpenAI, "openai"),
        (ASREngineMode::Groq, "groq"),
        (ASREngineMode::Deepgram, "deepgram"),
        (ASREngineMode::OpenAICompatibleCloud, "openAICompatibleCloud"),
    ];
    for (mode, raw) in expected_raw {
        let s = serde_json::to_string(&mode).unwrap();
        assert_eq!(s, format!("\"{raw}\""));
        let back: ASREngineMode = serde_json::from_str(&s).unwrap();
        assert_eq!(back, mode);
    }

    let mut settings = AppSettings::default();
    assert!(settings.is_private_app("1password.exe"));
    assert!(settings.is_private_app("1PASSWORD.EXE"));
    assert!(settings.is_private_app("keepassxc.exe"));
    assert!(settings.is_private_app("windowsterminal.exe"));
    assert!(settings.is_private_app("wt.exe"));
    assert!(settings.is_private_app("credentialuibroker.exe"));
    assert!(settings.is_private_app("mstsc.exe"));
    assert!(settings.is_private_app("com.apple.Terminal"));
    assert!(settings.is_private_app("com.apple.keychainaccess"));

    settings.asr_mode = ASREngineMode::GoogleGemini;
    settings.set_upload_consent(ASREngineMode::GoogleGemini, true);
    let mut cfg = ASREngineMode::VolcengineDoubao.default_config();
    cfg.volc_auth_mode = VolcengineAuthMode::AppKeyPair;
    settings.set_cloud_config(ASREngineMode::VolcengineDoubao, cfg);

    let json = serde_json::to_value(&settings).unwrap();
    assert!(json.get("localQwenURL").is_some());
    assert!(json.get("privateAppBundleIDs").is_some());
    assert!(json.get("autoSpaceCJK").is_some());
    assert!(json.get("showFloatingHUD").is_some());
    assert!(json.get("remoteLLMEndpoint").is_some());
    let volc = &json["cloudProviderConfigs"]["volcengineDoubao"];
    assert_eq!(volc["resourceID"], "volc.bigasr.auc_turbo");
    assert_eq!(volc["enableITN"], true);
    assert_eq!(volc["volcAuthMode"], "appKeyPair");

    let decoded: AppSettings = serde_json::from_value(json).unwrap();
    assert_eq!(decoded, settings);
}

#[test]
fn private_app_entries_are_normalized_to_something_that_can_match() {
    use crate::models::normalize_private_app_entry as norm;
    assert_eq!(norm(" keepass ").as_deref(), Some("keepass.exe"));
    assert_eq!(norm("KeePass.exe").as_deref(), Some("KeePass.exe"));
    assert_eq!(norm(r#""C:\Program Files\KeePass\KeePass.exe""#).as_deref(), Some("KeePass.exe"));
    assert_eq!(norm("com.apple.Terminal").as_deref(), Some("com.apple.Terminal"));
    assert_eq!(norm(r"C:\Tools\"), None);
    assert_eq!(norm("  "), None);

    // Pre-existing unnormalized entries loaded from settings.json must still match safely.
    let mut settings = AppSettings::default();
    settings.private_app_bundle_ids = vec![
        "custompass".to_string(),
        r#""C:\Tools\VaultApp.exe""#.to_string(),
        "com.apple.Terminal".to_string(),
    ];
    assert!(settings.is_private_app("CustomPass.exe"));
    assert!(settings.is_private_app("vaultapp.exe"));
    assert!(settings.is_private_app("com.apple.Terminal"));
    assert!(!settings.is_private_app("terminal.exe"));
}

#[test]
fn private_apps_list_windows_processes_first_without_touching_settings() {
    use crate::models::{default_private_apps, is_bundle_identifier, private_app_display_order};
    let apps = default_private_apps();
    let order = private_app_display_order(&apps);
    let shown: Vec<&str> = order.iter().map(|&i| apps[i].as_str()).collect();
    assert_eq!(shown[0], "1password.exe");
    let first_bundle = shown.iter().position(|a| is_bundle_identifier(a)).unwrap();
    assert!(shown[..first_bundle].iter().all(|a| a.ends_with(".exe")));
    assert!(shown[first_bundle..].iter().all(|a| is_bundle_identifier(a)));

    let mut sorted = order.clone();
    sorted.sort_unstable();
    assert_eq!(sorted, (0..apps.len()).collect::<Vec<_>>(), "every entry shown exactly once");
    assert_eq!(apps, default_private_apps(), "stored order is unchanged");
}

#[test]
fn custom_settings_compatible_with_mac_and_legacy_thresholds() {
    let old: AppSettings = serde_json::from_str(r#"{"hotkeyPreset":"rightOptionHold","rewriteTriggerMode":"chars"}"#).unwrap();
    assert_eq!(old.hotkey_mode, HotkeyTriggerMode::PushToTalk);
    assert_eq!(old.rewrite_trigger_mode, RewriteTriggerMode::Chars);
    let mut data = serde_json::to_value(&old).unwrap();
    data["useCustomHotkey"] = json!(true);
    data["customHotkey"] = json!({"key":75,"modifiers":5,"hold":false});
    let new: AppSettings = serde_json::from_value(data.clone()).unwrap();
    assert_eq!(new.hotkey_title(), "Ctrl+Shift+K");
    assert_eq!(new.hotkey_mode, HotkeyTriggerMode::Toggle);
    data["customHotkey"]["key"] = json!(0);
    let invalid: AppSettings = serde_json::from_value(data).unwrap();
    assert_eq!(invalid.active_hotkey(), None);
    assert_eq!(invalid.hotkey_mode, HotkeyTriggerMode::PushToTalk);
}

#[test]
fn test_settings_safe_endpoint_mutations_and_legacy_migration() {
    let mut settings = AppSettings::default();
    let custom = ASREngineMode::OpenAICompatibleCloud;
    let mut cfg = settings.cloud_config(custom);
    cfg.endpoint = "https://a.example.com/v1/audio/transcriptions".to_string();
    cfg.api_key_env_var = "CUSTOM_A_KEY".to_string();
    settings.set_cloud_config(custom, cfg.clone());
    settings.set_upload_consent(custom, true);
    settings.bind_custom_credential_endpoint(CredentialStorageMode::Keychain, &cfg.endpoint);
    assert!(settings.is_upload_consented(custom));
    assert!(settings.credential_matches_endpoint(custom, &cfg));

    // Change endpoint keeping api_key_env_var unchanged -> clears consent and env var. The saved key
    // is not used for the new address and works again once the old one is back.
    let mut cfg2 = cfg.clone();
    cfg2.endpoint = "https://b.example.com/v1/audio/transcriptions".to_string();
    settings.set_cloud_config(custom, cfg2.clone());
    assert!(!settings.credential_matches_endpoint(custom, &cfg2));
    assert!(settings.credential_matches_endpoint(custom, &cfg));
    assert!(!settings.is_upload_consented(custom));
    assert!(!settings.allow_external_audio_upload);
    assert_eq!(settings.cloud_config(custom).api_key_env_var, "");

    // Changing remote LLM endpoint resets allow_external_text_polish and remote_llm_key_env_var.
    settings.allow_external_text_polish = true;
    settings.remote_llm_key_env_var = "MY_LLM_KEY".to_string();
    assert!(settings.set_remote_llm_endpoint("https://llm.example.com/v1?x=1").is_err());
    assert!(settings.set_remote_llm_endpoint("https://user@llm.example.com/v1").is_err());
    assert!(settings.allow_external_text_polish);
    assert!(settings.set_remote_llm_endpoint("https://llm.example.com/v1").unwrap());
    assert!(!settings.allow_external_text_polish);
    assert_eq!(settings.remote_llm_key_env_var, "");

    // Legacy v0.1/v0.2 decode preserves consent only for active openAICompatibleCloud.
    let legacy = json!({
        "asrMode": "openAICompatibleCloud",
        "allowExternalAudioUpload": true,
        "cloudASREndpoint": "https://api.openai.com/v1/audio/transcriptions",
        "cloudASRModel": "whisper-1",
        "cloudASRKeyEnvVar": "OPENAI_API_KEY",
        "hotkeyPreset": "rightOptionHold"
    });
    let migrated: AppSettings = serde_json::from_value(legacy).unwrap();
    assert!(migrated.is_upload_consented(ASREngineMode::OpenAICompatibleCloud));
    assert_eq!(migrated.hotkey_mode, HotkeyTriggerMode::PushToTalk);
    assert_eq!(
        migrated.cloud_config(ASREngineMode::OpenAICompatibleCloud).credential_mode,
        CredentialStorageMode::Environment
    );

    // Malformed cloudProviderConfigs revokes upload consent.
    let corrupt_cfg = json!({
        "allowExternalAudioUpload": true,
        "consentedCloudProviders": ["openai"],
        "cloudProviderConfigs": "not-an-object"
    });
    let safe: AppSettings = serde_json::from_value(corrupt_cfg).unwrap();
    assert!(!safe.allow_external_audio_upload);
    assert!(safe.consented_cloud_providers.is_empty());
}

#[test]
fn test_engine_endpoint_security_matrix() {
    let allowed = [
        "http://127.0.0.1:8412",
        "https://127.0.0.1:8412",
        "http://localhost:8412",
        "http://[::1]:8412",
        "https://api.openai.com/v1/audio/transcriptions",
    ];
    for raw in allowed {
        assert!(
            EngineEndpoint::is_valid_config_endpoint(raw),
            "expected allowed: {raw}"
        );
    }

    let rejected = [
        "http://example.com/v1",
        "file://localhost/etc/passwd",
        "ftp://127.0.0.1:8412",
        "http://127.0.0.2:8412",
        "https://127.0.0.2:8412",
        "http://127.1:8412",
        "http://2130706433:8412",
        "http://0x7f000001:8412",
        "http://foo.localhost:8412",
        "https://foo.localhost",
        "https://localhost.",
        "http://[::ffff:127.0.0.1]:8412",
        "https://[::ffff:127.0.0.1]/v1",
        "http://[0:0:0:0:0:0:0:1]:8412",
        "https://user:pass@api.openai.com/v1",
        "https://user@api.openai.com/v1",
        "https://@api.openai.com/v1",
        "http://user@127.0.0.1:8412",
        "https://api.openai.com/v1?key=abc",
        "https://api.openai.com/v1#",
        "http://127.0.0.1:8412?",
    ];
    for raw in rejected {
        assert!(
            !EngineEndpoint::is_valid_config_endpoint(raw),
            "expected rejected: {raw}"
        );
    }

    // Verify Url::parse level check too.
    assert!(!EngineEndpoint::allowed(&Url::parse("https://127.0.0.2/").unwrap()));
    assert!(!EngineEndpoint::allowed(&Url::parse("https://[::ffff:127.0.0.1]/").unwrap()));
    assert!(!EngineEndpoint::allowed(&Url::parse("https://foo.localhost/").unwrap()));
    assert!(EngineEndpoint::allowed(&Url::parse("http://[::1]:8412/").unwrap()));

    // Provider-specific endpoint checks.
    assert!(ASREngineMode::AliyunQwen.accepts_endpoint(
        "https://dashscope-intl.aliyuncs.com/compatible-mode/v1/chat/completions"
    ));
    assert!(!ASREngineMode::AliyunQwen.accepts_endpoint("https://evil.example.com/v1"));
    assert!(!ASREngineMode::LocalQwenHTTP.accepts_endpoint("https://api.openai.com/v1"));
    assert!(ASREngineMode::LocalQwenHTTP.accepts_endpoint("http://127.0.0.1:8412"));
}

#[test]
fn test_redact_secrets_longest_first_and_truncation() {
    let text = "error with sk-abc123456 and   sk-abc\n\tand more";
    let redacted = redact_secrets(text, &["sk-abc", "sk-abc123456", ""]);
    assert_eq!(redacted, "error with [REDACTED] and [REDACTED] and more");
    assert!(!redacted.contains("123456"));

    let long_cjk = "测试".repeat(150); // 300 Unicode chars
    let trunc = redact_secrets(&long_cjk, &[]);
    assert_eq!(trunc.chars().count(), 241);
    assert!(trunc.ends_with('…'));
}

// MARK: - Scene, FocusGuard, Pinyin, Diff

#[test]
fn test_scene_detector_windows_and_macos() {
    assert_eq!(AppSceneDetector::detect("code.exe", "Visual Studio Code"), SceneMode::Coding);
    assert_eq!(AppSceneDetector::detect("wt.exe", "Terminal"), SceneMode::Coding);
    assert_eq!(AppSceneDetector::detect("pwsh.exe", ""), SceneMode::Coding);
    assert_eq!(AppSceneDetector::detect("idea64.exe", ""), SceneMode::Coding);
    assert_eq!(AppSceneDetector::detect("devenv.exe", ""), SceneMode::Coding);
    assert_eq!(AppSceneDetector::detect("wechat.exe", "WeChat"), SceneMode::Chat);
    assert_eq!(AppSceneDetector::detect("ms-teams.exe", ""), SceneMode::Chat);
    assert_eq!(AppSceneDetector::detect("olk.exe", ""), SceneMode::Email);
    assert_eq!(AppSceneDetector::detect("outlook.exe", ""), SceneMode::Email);
    assert_eq!(AppSceneDetector::detect("winword.exe", ""), SceneMode::Notes);
    assert_eq!(AppSceneDetector::detect("wps.exe", ""), SceneMode::Notes);
    assert_eq!(AppSceneDetector::detect("notepad.exe", ""), SceneMode::Notes);
    assert_eq!(AppSceneDetector::detect("com.apple.dt.Xcode", "Xcode"), SceneMode::Coding);
    assert_eq!(AppSceneDetector::detect("com.apple.mail", "Mail"), SceneMode::Email);
    // Avoid false positive on `barcode.exe` / `newt.exe`.
    assert_eq!(AppSceneDetector::detect("barcode.exe", "Barcode"), SceneMode::General);
    assert_eq!(AppSceneDetector::detect("newt.exe", "Newt"), SceneMode::General);
}

#[test]
fn test_focus_guard_and_diff_merge() {
    let a = FocusTarget::new(42, "notepad.exe", "Notepad");
    let b = FocusTarget::new(99, "chrome.exe", "Chrome");
    let me = FocusTarget::new(10, "qingyu.exe", "QingYu");

    assert!(a.matches(Some(&FocusTarget::new(42, "notepad.exe", "Other"))));
    assert!(!a.matches(Some(&FocusTarget::new(42, "other.exe", "Notepad"))));
    assert!(!FocusTarget::new(0, "notepad.exe", "N").matches(Some(&FocusTarget::new(0, "notepad.exe", "N"))));

    assert_eq!(
        FocusGuard::evaluate(Some(&a), Some(&a), "qingyu.exe", true, false),
        InsertionDecision::CopyOnlyNoPermission
    );
    assert_eq!(
        FocusGuard::evaluate(Some(&a), Some(&a), "qingyu.exe", true, true),
        InsertionDecision::InsertNow(a.clone())
    );
    assert_eq!(
        FocusGuard::evaluate(Some(&a), Some(&me), "qingyu.exe", true, true),
        InsertionDecision::ReactivateTargetFirst(a.clone())
    );
    assert_eq!(
        FocusGuard::evaluate(Some(&a), None, "qingyu.exe", true, true),
        InsertionDecision::ReactivateTargetFirst(a.clone())
    );
    assert_eq!(
        FocusGuard::evaluate(Some(&a), Some(&b), "qingyu.exe", true, true),
        InsertionDecision::ConfirmFocusSwitch {
            expected: a.clone(),
            actual: b.clone()
        }
    );
    assert!(matches!(
        FocusGuard::evaluate(Some(&a), Some(&a), "qingyu.exe", false, true),
        InsertionDecision::CopyOnlyTargetGone(_)
    ));

    let baseline = "用 GitHub 发给我。";
    let undo = "用 Git Hub 发给我。";
    assert_eq!(
        TextDiff::merging_toggle(baseline, "🔍用 GitHub 发给你。🌤️", undo).as_deref(),
        Some("🔍用 Git Hub 发给你。🌤️")
    );
    assert_eq!(TextDiff::merging_toggle(baseline, "用 GitLab 发给我。", undo), None);
    assert_eq!(TextDiff::merging_toggle("甲乙", "甲丙乙", "甲丁乙"), None);
}

#[test]
fn test_pinyin_helper() {
    let a = PinyinHelper::analyze("清语 IME");
    assert_eq!(a.syllables, vec!["qing", "yu", "ime"]);
    assert_eq!(a.joined, "qing yu ime");
    assert_eq!(a.initials, "qyi");
    assert_eq!(PinyinHelper::compare_chinese_pinyin("原型", "圆形", false), MatchQuality::Exact);
    assert_eq!(PinyinHelper::compare_chinese_pinyin("轻量", "清亮", false), MatchQuality::Exact);
    assert_eq!(PinyinHelper::compare_chinese_pinyin("部署", "部属", false), MatchQuality::Exact);
    assert_eq!(PinyinHelper::compare_chinese_pinyin("复用", "附用", false), MatchQuality::Exact);
    assert_eq!(PinyinHelper::compare_chinese_pinyin("评审", "平审", false), MatchQuality::Exact);
    assert_eq!(PinyinHelper::compare_chinese_pinyin("评审", "频审", false), MatchQuality::None);
    assert_eq!(PinyinHelper::compare_chinese_pinyin("评审", "频审", true), MatchQuality::Fuzzy);
    assert_eq!(PinyinHelper::compare_chinese_pinyin("智能", "自能", false), MatchQuality::None);
    assert_eq!(PinyinHelper::compare_chinese_pinyin("智能", "自能", true), MatchQuality::Fuzzy);
    assert_eq!(PinyinHelper::compare_chinese_pinyin("智能", "自冷", true), MatchQuality::None); // 2 diffs
    assert_eq!(PinyinHelper::fuzzy_normalize("zhang"), "zan");
    assert_eq!(PinyinHelper::fuzzy_normalize("ling"), "nin");
    assert_eq!(PinyinHelper::joined("绿茶"), "lu cha");
}

// MARK: - Formatter

#[test]
fn test_formatter_protects_spans_windows_paths_names_and_no_cascade() {
    let entry = |term: &str, aliases: &[&str]| {
        LexiconEntry::with_options(
            Uuid::new_v4(),
            term,
            LexiconCategory::General,
            aliases.iter().map(|s| s.to_string()).collect(),
            10,
            None,
            false,
            true,
            "",
        )
    };
    let entries = vec![
        entry("甲乙", &["测试词"]),
        entry("丙丁", &["甲乙"]),
        entry("黎明", &["李明"]),
        entry("API", &["api"]),
    ];
    let raw = r#"测试词和甲乙，请发给李明。api `api` https://api.test/api “api” a@api.test /tmp/api C:\foo\api.txt my_api_key"#;
    let expected = r#"甲乙和丙丁，请发给李明。API `api` https://api.test/api “api” a@api.test /tmp/api C:\foo\api.txt my_api_key"#;
    let (out_str, _) = ChineseFormatter::apply_aliases(raw, &entries);
    assert_eq!(out_str, expected);

    let settings = AppSettings::default();
    let formatted = ChineseFormatter::format(raw, SceneMode::General, &settings, &entries, None);
    assert_eq!(
        ChineseFormatter::reapply_with_decisions(raw, &formatted.edits, &settings, SceneMode::General),
        expected
    );

    // Windows path must not be mangled by punctuation/spacing rules.
    let win_raw = r#"打开 C:\demo\foo_bar.txt 查看。"#;
    let win_out = ChineseFormatter::format(win_raw, SceneMode::Coding, &settings, &[], None);
    assert!(win_out.primary_text.contains(r#"C:\demo\foo_bar.txt"#));
}

#[test]
fn test_formatter_fillers_enumeration_spoken_numbers_and_reapply() {
    let settings = AppSettings::default();
    let raw = "第一名是李明，第二名是张总。标注“甲，嗯，乙”和 `甲，嗯，乙`。";
    let out = ChineseFormatter::format(raw, SceneMode::Notes, &settings, &[], None);
    assert_eq!(out.primary_text, raw);
    assert_eq!(ChineseFormatter::format_enumeration("「第一，原文。第二，原文。」"), None);
    assert_eq!(ChineseFormatter::format_enumeration("先说。第一，第二，完毕。"), None);
    assert_eq!(
        ChineseFormatter::format_enumeration("第一，甲。第二，乙。").as_deref(),
        Some("1. 甲。\n2. 乙。")
    );
    assert_eq!(
        ChineseFormatter::strip_fillers("“甲，嗯，乙”。好，嗯，继续。"),
        "“甲，嗯，乙”。好，继续。"
    );

    // Independent identical filler edits.
    let dup_raw = "甲，嗯，乙。丙，嗯，丁。";
    let mut edits = ChineseFormatter::format(dup_raw, SceneMode::General, &settings, &[], None).edits;
    let first = edits.iter().position(|e| e.kind == EditKind::FillerRemoval).unwrap();
    edits[first].applied = false;
    assert_eq!(
        ChineseFormatter::recompute_text(dup_raw, &edits, &settings, SceneMode::General),
        "甲，嗯，乙。丙，丁。"
    );

    // Spoken numbers 0..=65535 and suggestion-only behavior.
    assert_eq!(parse_chinese_cardinal("零"), Some(0));
    assert_eq!(parse_chinese_cardinal("十"), Some(10));
    assert_eq!(parse_chinese_cardinal("八千四百一十二"), Some(8412));
    assert_eq!(parse_chinese_cardinal("六万五千五百三十五"), Some(65535));
    assert_eq!(parse_chinese_cardinal("六万五千五百三十六"), None);
    assert_eq!(parse_chinese_cardinal("两百"), Some(200));
    assert_eq!(parse_chinese_cardinal("一一"), None);
    assert_eq!(parse_chinese_cardinal("八四一二"), None);

    let sp_raw = "请核对三点一四版本和百分之一百覆盖率。本地端口八千四百一十二，不要改动。";
    let mut auto_hi = AppSettings::default();
    auto_hi.auto_apply_high_risk_edits = true;
    let sp_out = ChineseFormatter::format(sp_raw, SceneMode::Coding, &auto_hi, &[], None);
    assert_eq!(sp_out.primary_text, sp_raw);
    let mut sp_edits: Vec<TextEditItem> = sp_out
        .edits
        .into_iter()
        .filter(|e| e.kind == EditKind::SpokenNumber)
        .collect();
    assert_eq!(sp_edits.len(), 3);
    assert!(sp_edits.iter().all(|e| !e.applied && e.risk == EditRisk::High));
    for e in &mut sp_edits {
        e.applied = true;
    }
    assert_eq!(
        ChineseFormatter::reapply_with_decisions(sp_raw, &sp_edits, &auto_hi, SceneMode::Coding),
        "请核对 3.14 版本和 100% 覆盖率。本地端口 8412，不要改动。"
    );

    // Local alias checks do not apply to AI replies.
    assert!(ChineseFormatter::number_or_negation_risk("不要发，不要删", "不要发，删").is_some());
    assert!(ChineseFormatter::number_or_negation_risk("-3.14", "3.14").is_some());
    let polished = ChineseFormatter::format("不要删", SceneMode::General, &auto_hi, &[], Some("删"));
    assert_eq!(polished.primary_text, "删");
}

#[test]
fn alias_ranges_keep_case_boundaries_and_unicode_folding() {
    use crate::formatter::find_alias_matches;
    let text = "Rivnax, RIVNAX. rivnax.dev @rivnax /rivnax a-rivnax rivnax9 rivnax_";
    assert_eq!(find_alias_matches(text, "rivNax", &[]), [(0, 6), (8, 14)]);
    assert_eq!(find_alias_matches(text, "rivNax", &[(1, 2)]), [(8, 14)]);
    assert_eq!(find_alias_matches("C++ c++ C+ Cpp", "c++", &[]), [(0, 3), (4, 7)]);
    assert_eq!(find_alias_matches("A G Y, a g y", "a G y", &[]), [(0, 5), (7, 12)]);
    // The Kelvin sign folds to ASCII k but takes three UTF-8 bytes.
    assert_eq!(find_alias_matches("给Kite。", "kite", &[]), [(3, 9)]);
}

#[test]
fn test_formatter_homophone_and_high_risk_alias() {
    let entries = LexiconStore::default_entries();
    let settings = AppSettings::default();
    // "A T I" -> "API" is high-risk (different ASCII letters), must be suggested not auto-applied.
    let ati = ChineseFormatter::format("这个 A T I 很好用", SceneMode::General, &settings, &entries, None);
    assert!(ati.primary_text.contains("A T I"));
    assert!(ati.edits.iter().any(|e| e.kind == EditKind::AliasCorrection && e.risk == EditRisk::High && !e.applied && e.replacement == "API"));

    // "Git Hub" -> "GitHub" is low-risk, auto-applied.
    let gh = ChineseFormatter::format("发到 Git Hub 上", SceneMode::General, &settings, &entries, None);
    assert!(gh.primary_text.contains("GitHub"));

    // Homophone "圆形" -> "原型" suggested only, never auto-applied.
    let homo = ChineseFormatter::format("先看圆形方案", SceneMode::General, &settings, &entries, None);
    assert!(homo.primary_text.contains("圆形"));
    assert!(homo.edits.iter().any(|e| e.kind == EditKind::Homophone && e.original == "圆形" && e.replacement == "原型" && !e.applied));
}

#[test]
fn test_formatter_self_correction_and_associations() {
    let settings = AppSettings::default();
    let sc_raw = "明天两点开会，不对，是三点";
    let sc_out = ChineseFormatter::format(sc_raw, SceneMode::General, &settings, &[], None);
    // Suggestion-only by default.
    assert_eq!(sc_out.primary_text, sc_raw);
    let mut sc_edits = sc_out.edits.clone();
    let sc_idx = sc_edits.iter().position(|e| e.kind == EditKind::SelfCorrection).unwrap();
    assert_eq!(sc_edits[sc_idx].risk, EditRisk::High);
    assert!(!sc_edits[sc_idx].applied);
    assert_eq!(sc_edits[sc_idx].replacement, "明天三点开会");
    sc_edits[sc_idx].applied = true;
    assert_eq!(
        ChineseFormatter::reapply_with_decisions(sc_raw, &sc_edits, &settings, SceneMode::General),
        "明天三点开会"
    );

    // Clause-level self-correction with leading subject+time preservation.
    assert_eq!(
        ChineseFormatter::resolve_self_corrections("我们今天把原型跑通。不对，是先用测一下延迟"),
        "我们今天先用测一下延迟"
    );

    // Partial association continuation & trailing whitespace preservation.
    let rules = vec![
        AssociationRule::new("明天", "上午方便吗？", "日程", 13),
        AssociationRule::new("明天", "下午我把更新版发给你。", "日程", 12),
    ];
    let suggestions = ChineseFormatter::predict_associations("明天下午", &rules, &[], &[], 5);
    assert_eq!(suggestions.len(), 1);
    assert_eq!(suggestions[0].display_text, "我把更新版发给你。");
    assert_eq!(
        ChineseFormatter::apply_association(&suggestions[0], "明天下午"),
        "明天下午我把更新版发给你。"
    );
    let lex = vec![LexiconEntry::new("GitHub"), LexiconEntry::new("清语")];
    for (input, expected) in [("请看 Git  ", "请看 GitHub  "), ("开始清\n", "开始清语\n")] {
        let items = ChineseFormatter::predict_associations(input, &[], &lex, &[], 5);
        assert_eq!(ChineseFormatter::apply_association(&items[0], input), expected);
    }
}

// MARK: - Store

#[test]
fn test_store_defaults_persistence_corrupt_refusal_and_history_cap() {
    let dir = TempDir::new("store");
    let mut store = LexiconStore::open(Some(dir.path().to_path_buf()), true);
    assert_eq!(store.entries.len(), 59);
    assert_eq!(store.associations.len(), 29);

    // Undo snapshot round-trip.
    let snap = store.snapshot_entries("before delete");
    let first_id = store.entries[0].id;
    store.delete_entry(first_id);
    assert_eq!(store.entries.len(), 58);
    assert!(store.restore_snapshot(snap));
    assert_eq!(store.entries.len(), 59);

    // History cap 300.
    for i in 0..315 {
        store.append_history(HistoryRecord {
            revised_text: None,
            id: Uuid::new_v4(),
            timestamp: Utc::now(),
            active_app_name: "Notepad".to_string(),
            scene: SceneMode::Notes,
            raw_text: format!("raw {i}"),
            final_text: format!("final {i}"),
            selected_style: CandidateStyle::Polished,
            asr_engine_label: "local".to_string(),
            engine_location: EngineLocation::Local,
            asr_latency_ms: 100,
            applied_replacements: Vec::new(),
            applied_edits: Vec::new(),
        });
    }
    assert_eq!(store.history.len(), 300);
    assert_eq!(store.history[0].raw_text, "raw 314");

    // Reload preserves everything.
    let reloaded = LexiconStore::open(Some(dir.path().to_path_buf()), false);
    assert_eq!(reloaded.entries.len(), 59);
    assert_eq!(reloaded.history.len(), 300);

    // Corrupt JSON must not be overwritten.
    let corrupt_dir = TempDir::new("store-corrupt");
    let lex_path = corrupt_dir.path().join("lexicon.json");
    fs::write(&lex_path, b"{partial").unwrap();
    let mut cstore = LexiconStore::open(Some(corrupt_dir.path().to_path_buf()), true);
    assert!(cstore.last_persistence_error.is_some());
    assert!(cstore.unreadable_files.contains("lexicon.json"));
    assert!(cstore.entries.is_empty());
    let preview = cstore.preview_import("新词", LexiconCategory::Custom, None);
    let applied = cstore.apply_import_preview(&preview, true, true);
    assert_eq!(applied.added, 0);
    assert_eq!(fs::read(&lex_path).unwrap(), b"{partial");
}

#[test]
fn test_store_imports_and_conflicts() {
    let dir = TempDir::new("store-import");
    let mut store = LexiconStore::open(Some(dir.path().to_path_buf()), false);
    store.upsert_entry(LexiconEntry::with_options(
        Uuid::new_v4(),
        "API",
        LexiconCategory::Tech,
        vec!["api".to_string()],
        1,
        None,
        false,
        false,
        "",
    ));
    let preview = store.preview_import(
        "Foo\nfoo -> Bar\nBAZ -> Foo\nbaz\nA P I -> API\na p i -> api\nRust=锈语言,rustlang",
        LexiconCategory::Custom,
        None,
    );
    let statuses: Vec<ImportRowStatus> = preview.rows.iter().map(|r| r.status).collect();
    assert_eq!(
        statuses,
        vec![
            ImportRowStatus::Add,
            ImportRowStatus::Conflict,
            ImportRowStatus::Merge,
            ImportRowStatus::Conflict,
            ImportRowStatus::Merge,
            ImportRowStatus::Duplicate,
            ImportRowStatus::Add,
        ]
    );
    let res = store.apply_import_preview(&preview, true, true);
    assert_eq!(res.added, 2);
    assert_eq!(res.merged, 2);
    assert_eq!(res.skipped, 3);

    // CSV with BOM + CRLF + quoted comma.
    let csv = "\u{FEFF}term,category,aliases,frequency,pinned,note\r\nTool,tech,\"tool x,Tool X,另名\",12,true,\"说明,详细\"";
    let cp = store.preview_import(csv, LexiconCategory::Custom, Some("csv"));
    assert_eq!(cp.add_count(), 1);
    assert_eq!(cp.rows[0].aliases, vec!["tool x", "另名"]);
    assert_eq!(cp.rows[0].note, "说明,详细");

    // TSV export + JSON export/import round-trip.
    // As on the Mac, "=" is ordinary text. Reading it as "term=alias" turned "误识别=标准词" backwards.
    let tsv = store.export_tsv();
    assert!(tsv.contains("Rust=锈语言,rustlang\tcustom\t"), "{tsv}");
    let exported = store.export_json().unwrap();
    let dir2 = TempDir::new("store-import-2");
    let mut store2 = LexiconStore::open(Some(dir2.path().to_path_buf()), false);
    let jres = store2.import_json(&exported).unwrap();
    assert_eq!(jres.entries_added, 3);

    // Duplicate alias conflict detection.
    store2.entries.push(LexiconEntry::with_options(
        Uuid::new_v4(),
        "Dup",
        LexiconCategory::Custom,
        vec!["api".to_string()],
        1,
        None,
        false,
        true,
        "",
    ));
    assert!(store2
        .find_conflicts()
        .iter()
        .any(|c| c.kind == LexiconConflictKind::DuplicateAlias));

    // Stale preview cannot override newly introduced conflict.
    let dir3 = TempDir::new("store-stale");
    let mut store3 = LexiconStore::open(Some(dir3.path().to_path_buf()), false);
    let stale_preview = store3.preview_import("代称 -> 清语", LexiconCategory::Custom, None);
    store3.upsert_entry(LexiconEntry::new("代称"));
    assert_eq!(store3.apply_import_preview(&stale_preview, true, true).skipped, 1);
    assert_eq!(store3.entries.len(), 1);
    assert_eq!(store3.entries[0].term, "代称");

    // Imported JSON cannot overwrite local UUIDs.
    let local_id = store3.entries[0].id;
    let foreign = LexiconEntry::with_options(
        local_id,
        "外来词",
        LexiconCategory::Custom,
        vec![],
        1,
        None,
        false,
        true,
        "",
    );
    let bundle_json = serde_json::to_string(&LexiconExportBundle::new(vec![foreign], vec![])).unwrap();
    assert_eq!(store3.import_json(&bundle_json).unwrap().entries_added, 1);
    assert_eq!(store3.entries.iter().find(|e| e.id == local_id).unwrap().term, "代称");
    assert_eq!(store3.entries.len(), 2);
}

// MARK: - LocalQwenASRClient & Cloud ASR

#[tokio::test]
async fn xasr_preview_requires_opt_in_and_handles_revisions() {
    let dir = TempDir::new("xasr-preview");
    let wav = dir.path().join("sample.wav");
    fs::write(&wav, make_pcm16_wav(16_000, 1, &[0u8; 320])).unwrap();
    let (url, seen) = spawn_mock_server(move |req| match req.target.as_str() {
        "/health" => MockResponse::json(200, json!({
            "ok":true, "service":"qingyu-xasr-v1", "model":"X-ASR", "preview":"ndjson-v1"
        })),
        "/stream/start" => MockResponse {
            status: 200,
            headers: vec![("Content-Type".to_owned(), "application/x-ndjson".to_owned())],
            body: "{\"text\":\"时机\"}\ninvalid\n{\"text\":\"实机测试 X\"}\n".as_bytes().to_vec(),
        },
        _ => MockResponse::text(404, "nope"),
    }).await;
    let client = LocalQwenASRClient::new(url, 5.0, false);
    client.start_xasr_stream(&wav).await;
    let (tx, rx) = tokio::sync::watch::channel(String::new());
    client.stream_xasr(&wav, Some(tx)).await;
    assert_eq!(&*rx.borrow(), "实机测试 X");
    let requests = seen.lock().unwrap();
    assert_ne!(requests[1].headers.get("accept").map(String::as_str), Some("application/x-ndjson"));
    assert_eq!(requests[3].headers["accept"], "application/x-ndjson");
}

#[tokio::test]
async fn xasr_starts_only_after_a_compatible_health_reply() {
    let dir = TempDir::new("xasr-start");
    let wav = dir.path().join("sample.wav");
    fs::write(&wav, make_pcm16_wav(16_000, 1, &[0u8; 320])).unwrap();
    for compatible in [false, true] {
        let (url, seen) = spawn_mock_server(move |req| match req.target.as_str() {
            "/health" if compatible => MockResponse::json(200, json!({
                "ok":true, "service":"qingyu-xasr-v1", "model":"X-ASR-zh-en-480ms-int8"
            })),
            "/health" => MockResponse::json(200, json!({"ok":true, "model":"SenseVoice"})),
            "/stream/start" => MockResponse::text(202, "OK"),
            _ => MockResponse::text(404, "nope"),
        }).await;
        let client = LocalQwenASRClient::new(url, 5.0, false);
        client.start_xasr_stream(&wav).await;
        let requests = seen.lock().unwrap();
        assert_eq!(requests.len(), if compatible { 2 } else { 1 });
        assert_eq!(requests[0].target, "/health");
        if compatible { assert_eq!(requests[1].target, "/stream/start"); }
    }
    let client = LocalQwenASRClient::new(LocalQwenASRClient::XASR_ADDRESS, 5.0, true);
    assert_eq!(client.display_name(), "X-ASR");
    assert!(xasr_setup_prompt().contains("18414"));
}

#[tokio::test]
async fn sense_voice_reuses_shared_service_without_starting_qwen() {
    let dir = TempDir::new("sense-voice");
    let wav = dir.path().join("sample.wav");
    fs::write(&wav, make_pcm16_wav(16_000, 1, &[0u8; 320])).unwrap();
    let (backup, requests) = spawn_mock_server(|_| MockResponse::text(503, "not ready")).await;
    for model in ["SenseVoiceSmall-int8", "sherpa-onnx-sense-voice-zh-en", "sense_voice"] {
        let (shared, _) = spawn_mock_server(move |req| match req.target.as_str() {
            "/health" => MockResponse::json(200, json!({"ok": true, "model": model})),
            "/transcribe" => MockResponse::text(200, "语音测试"),
            _ => MockResponse::text(404, "nope"),
        }).await;
        let c = LocalQwenASRClient::with_test_resident(&shared, &backup, 5.0, true, true);
        let status = c.check_health().await;
        assert!(status.is_healthy);
        assert_eq!(status.local_state, Some(LocalServiceState::Shared));
        assert!(status.is_sense_voice);
        let result = c.transcribe(&wav, &[], None).await.unwrap();
        assert_eq!(result.engine_label, "SenseVoice");
        assert_eq!(result.location, EngineLocation::Local);
    }
    assert!(requests.lock().unwrap().is_empty());
    let (resident, _) = spawn_mock_server(|req| match req.target.as_str() {
        "/health" => MockResponse::json(200, json!({"ok": true, "model": "SenseVoice", "service": "qingyu-local-v1"})),
        _ => MockResponse::text(200, "语音测试"),
    }).await;
    let (unrelated, _) = spawn_mock_server(|_| MockResponse::text(404, "nope")).await;
    let client = LocalQwenASRClient::with_test_resident(unrelated, resident, 5.0, true, true);
    let status = client.check_health().await;
    assert_eq!(status.local_state, Some(LocalServiceState::ResidentWithConflict));
    assert!(status.is_sense_voice);
    assert_eq!(client.transcribe(&wav, &[], None).await.unwrap().engine_label, "SenseVoice");
    let dedicated = LocalQwenASRClient::new(LocalQwenASRClient::SENSE_VOICE_ADDRESS, 5.0, true);
    assert_eq!(dedicated.display_name(), "SenseVoice");
}

#[tokio::test]
async fn paraformer_is_shared_on_the_common_port_and_named_by_the_service() {
    let dir = TempDir::new("paraformer");
    let wav = dir.path().join("sample.wav");
    fs::write(&wav, make_pcm16_wav(16_000, 1, &[0u8; 320])).unwrap();
    let (backup, requests) = spawn_mock_server(|_| MockResponse::text(503, "not ready")).await;
    let (shared, seen) = spawn_mock_server(|req| match req.target.as_str() {
        "/health" => MockResponse::json(200, json!({"ok": true, "model": "Paraformer-zh-small-int8"})),
        "/transcribe" => MockResponse::text(200, "语音测试"),
        _ => MockResponse::text(404, "nope"),
    }).await;
    let c = LocalQwenASRClient::with_test_resident(&shared, &backup, 5.0, true, true);
    let status = c.check_health().await;
    assert_eq!(status.local_state, Some(LocalServiceState::Shared));
    assert!(status.is_healthy && status.is_paraformer && !status.is_sense_voice && !status.is_xasr);
    assert_eq!(c.transcribe(&wav, &["时砚".into()], None).await.unwrap().engine_label, "Paraformer");
    assert!(requests.lock().unwrap().is_empty());
    assert!(!String::from_utf8_lossy(&seen.lock().unwrap().last().unwrap().body).contains("words"), "only Qwen reads a word list");
    for (address, name) in [
        (LocalQwenASRClient::PARAFORMER_ADDRESS, Some("Paraformer")),
        (LocalQwenASRClient::SENSE_VOICE_ADDRESS, Some("SenseVoice")),
        (LocalQwenASRClient::XASR_ADDRESS, Some("X-ASR")),
        (LocalQwenASRClient::SHARED_ADDRESS, None),
        ("http://127.0.0.1:9111", None),
    ] {
        assert_eq!(LocalQwenASRClient::dedicated_name(&format!(" {address}/ ")), name);
    }
    assert_eq!(LocalQwenASRClient::new(LocalQwenASRClient::PARAFORMER_ADDRESS, 5.0, true).display_name(), "Paraformer");
}

#[tokio::test]
async fn tiny_asr_is_shared_on_the_common_port_and_named_by_the_service() {
    let dir = TempDir::new("tinyasr");
    let wav = dir.path().join("sample.wav");
    fs::write(&wav, make_pcm16_wav(16_000, 1, &[0u8; 320])).unwrap();
    let (backup, _) = spawn_mock_server(|_| MockResponse::text(503, "not ready")).await;
    let (shared, seen) = spawn_mock_server(|req| match req.target.as_str() {
        "/health" => MockResponse::json(200, json!({"ok": true, "model": "TinyASR-zh"})),
        "/transcribe" => MockResponse::text(200, "语音测试"),
        _ => MockResponse::text(404, "nope"),
    }).await;
    let c = LocalQwenASRClient::with_test_resident(&shared, &backup, 5.0, true, true);
    let status = c.check_health().await;
    assert_eq!(status.local_state, Some(LocalServiceState::Shared));
    assert!(status.is_healthy && status.is_tiny_asr && !status.is_paraformer && !status.is_sense_voice && !status.is_xasr);
    assert_eq!(c.transcribe(&wav, &["时砚".into()], None).await.unwrap().engine_label, "TinyASR");
    assert!(!String::from_utf8_lossy(&seen.lock().unwrap().last().unwrap().body).contains("words"), "only Qwen reads a word list");
    assert_eq!(LocalQwenASRClient::dedicated_name(" http://127.0.0.1:18416/ "), Some("TinyASR"));
    assert_eq!(LocalQwenASRClient::new(LocalQwenASRClient::TINY_ASR_ADDRESS, 5.0, true).display_name(), "TinyASR");
}

#[tokio::test]
async fn test_local_qwen_tarobird_and_agent_states() {
    let status_mode = Arc::new(Mutex::new("ready"));
    let sm = Arc::clone(&status_mode);
    let (tb_url, _) = spawn_mock_server(move |req| match req.target.as_str() {
        "/health" => MockResponse::text(200, "ok"),
        "/status" => match *sm.lock().unwrap() {
            "ready" => MockResponse::json(200, json!({"service": "tarobot-qwen3-asr", "format": 1, "exiting": false, "modelPresent": true})),
            "exiting" => MockResponse::json(200, json!({"service": "tarobot-qwen3-asr", "format": 1, "exiting": true})),
            "missing" => MockResponse::json(200, json!({"service": "tarobot-qwen3-asr", "format": 1, "modelPresent": false})),
            "foreign" => MockResponse::json(200, json!({"service": "other", "format": 1})),
            _ => MockResponse::text(500, "boom"),
        },
        _ => MockResponse::text(404, "not found"),
    })
    .await;

    let client = LocalQwenASRClient::new(&tb_url, 5.0, false);
    assert_eq!(client.check_health().await.local_state, Some(LocalServiceState::Shared));
    *status_mode.lock().unwrap() = "exiting";
    assert_eq!(client.check_health().await.local_state, Some(LocalServiceState::Loading));
    *status_mode.lock().unwrap() = "missing";
    assert_eq!(client.check_health().await.local_state, Some(LocalServiceState::Failed));
    *status_mode.lock().unwrap() = "foreign";
    assert_eq!(client.check_health().await.local_state, Some(LocalServiceState::Conflict));

    // qingyu-local-v1 states.
    let agent_state = Arc::new(Mutex::new("standby"));
    let ag = Arc::clone(&agent_state);
    let (agent_url, _) = spawn_mock_server(move |_| {
        let st = *ag.lock().unwrap();
        MockResponse::json(200, json!({"service": "qingyu-local-v1", "model": "Qwen3-ASR-0.6B", "ok": st == "ready", "state": st}))
    })
    .await;
    let ac = LocalQwenASRClient::new(&agent_url, 5.0, false);
    assert_eq!(ac.check_health().await.local_state, Some(LocalServiceState::Loading));
    *agent_state.lock().unwrap() = "loading";
    assert_eq!(ac.check_health().await.local_state, Some(LocalServiceState::Loading));
    *agent_state.lock().unwrap() = "failed";
    assert_eq!(ac.check_health().await.local_state, Some(LocalServiceState::Failed));
    *agent_state.lock().unwrap() = "ready";
    assert_eq!(ac.check_health().await.local_state, Some(LocalServiceState::Resident));

    // 8412 conflict + 18412 ready -> ResidentWithConflict.
    let (bad_url, _) = spawn_mock_server(|_| MockResponse::text(200, "not-json")).await;
    let dual = LocalQwenASRClient::with_test_resident(&bad_url, &agent_url, 5.0, true, true);
    let h = dual.check_health().await;
    assert_eq!(h.local_state, Some(LocalServiceState::ResidentWithConflict));
    assert!(h.is_healthy);
}

#[tokio::test]
async fn test_local_qwen_503_replay_422_redirect_and_size_limit() {
    let dir = TempDir::new("local-asr");
    let wav_path = dir.path().join("sample.wav");
    fs::write(&wav_path, make_pcm16_wav(16_000, 1, &[0u8; 320])).unwrap();

    // Shared starts conflict (simulating unavailable on initial resolve), then flips to Shared when resident returns 503.
    let shared_ready = Arc::new(Mutex::new(false));
    let sr = Arc::clone(&shared_ready);
    let (shared_url, shared_reqs) = spawn_mock_server(move |req| match req.target.as_str() {
        "/health" => {
            if *sr.lock().unwrap() {
                MockResponse::text(200, "ok")
            } else {
                MockResponse::text(404, "not ready")
            }
        }
        "/status" => MockResponse::json(200, json!({"service": "tarobot-qwen3-asr", "format": 1})),
        "/transcribe" => MockResponse::text(200, "已切换成功"),
        _ => MockResponse::text(404, "nope"),
    })
    .await;

    let sr_agent = Arc::clone(&shared_ready);
    let (resident_url, resident_reqs) = spawn_mock_server(move |req| match req.target.as_str() {
        "/health" => MockResponse::json(200, json!({"service": "qingyu-local-v1", "model": "Qwen3-ASR-0.6B", "ok": true, "state": "ready"})),
        "/transcribe" => {
            *sr_agent.lock().unwrap() = true;
            MockResponse::text(503, "model not ready")
        }
        _ => MockResponse::text(404, "nope"),
    })
    .await;

    let client = LocalQwenASRClient::with_test_resident(&shared_url, &resident_url, 5.0, true, true);
    let res = client.transcribe(&wav_path, &["时砚".into()], Some("zh")).await.unwrap();
    assert_eq!(res.text, "已切换成功");
    for reqs in [&resident_reqs, &shared_reqs] {
        let sent = reqs.lock().unwrap().iter().find(|r| r.method == "POST").unwrap().body.clone();
        assert_eq!(serde_json::from_slice::<serde_json::Value>(&sent).unwrap()["words"], json!(["时砚"]));
    }
    assert_eq!(resident_reqs.lock().unwrap().iter().filter(|r| r.method == "POST").count(), 1);
    assert_eq!(shared_reqs.lock().unwrap().iter().filter(|r| r.method == "POST").count(), 1);

    // 422 empty transcript.
    let (empty_url, _) = spawn_mock_server(|_| MockResponse::text(422, "no speech recognized")).await;
    let ec = LocalQwenASRClient::new(&empty_url, 5.0, false);
    assert_eq!(ec.transcribe(&wav_path, &[], None).await, Err(ASRError::EmptyTranscript));

    // Redirect must NOT be followed.
    let (sink_url, sink_reqs) = spawn_mock_server(|_| MockResponse::text(200, "leaked")).await;
    let sink_clone = sink_url.clone();
    let (redir_url, _) = spawn_mock_server(move |_| {
        MockResponse::text(307, "redirect").with_header("Location", format!("{sink_clone}/transcribe"))
    })
    .await;
    let rc = LocalQwenASRClient::new(&redir_url, 5.0, false);
    assert_eq!(rc.check_health().await.local_state, Some(LocalServiceState::Conflict));
    assert!(matches!(rc.transcribe(&wav_path, &[], None).await, Err(ASRError::ServerError(307, _))));
    assert!(sink_reqs.lock().unwrap().is_empty());

    // Only an upload has a 25 MB limit; the local service just gets a path.
    let big_path = dir.path().join("big.wav");
    let f = fs::File::create(&big_path).unwrap();
    f.set_len((26 * 1024 * 1024) as u64).unwrap();
    drop(f);
    assert!(!matches!(
        ec.transcribe(&big_path, &[], None).await,
        Err(ASRError::AudioTooLarge(..))
    ));

    // Offline server & 503 without ready shared must NOT replay.
    let dead = unused_loopback_url().await;
    assert_eq!(
        LocalQwenASRClient::new(&dead, 3.0, false).check_health().await.local_state,
        Some(LocalServiceState::Offline)
    );
    let (res_503, _) = spawn_mock_server(|req| match req.target.as_str() {
        "/health" => MockResponse::json(200, json!({"service": "qingyu-local-v1", "model": "Qwen3-ASR-0.6B", "ok": true, "state": "ready"})),
        _ => MockResponse::text(503, "model not ready"),
    })
    .await;
    let no_replay = LocalQwenASRClient::with_test_resident(&dead, &res_503, 5.0, true, true);
    assert!(matches!(no_replay.transcribe(&wav_path, &[], None).await, Err(ASRError::ServiceUnavailable(_))));
    assert!(LocalQwenASRClient::is_default_address("http://127.0.0.1:8412"));
    assert!(LocalQwenASRClient::is_default_address("http://127.0.0.1:8412/"));
    assert!(!LocalQwenASRClient::is_default_address("http://127.0.0.1:8413"));
    assert!(!LocalQwenASRClient::is_default_address("http://localhost:8412"));
    assert!(!LocalQwenASRClient::is_default_address("http://127.1:8412"));
}

#[tokio::test]
async fn test_cloud_asr_providers_and_no_context_hint_leak() {
    let dir = TempDir::new("cloud-asr");
    let wav_path = dir.path().join("test.wav");
    fs::write(&wav_path, make_pcm16_wav(16_000, 1, &[1u8, 2, 3, 4])).unwrap();
    let secret_hints = vec!["PRIVATE_HOTWORD_XYZ".to_string()];

    // WAV header parsing.
    assert_eq!(
        CloudASRSupport::parse_wav_pcm16(&make_pcm16_wav(44_100, 2, &[0u8; 8])),
        Some(WavPcm16Info { sample_rate: 44_100, channels: 2 })
    );
    assert_eq!(CloudASRSupport::parse_wav_pcm16(b"not a wav"), None);
    let mut bad_fmt = make_pcm16_wav(16_000, 1, &[0u8; 8]);
    bad_fmt[20] = 3; // IEEE float, not PCM
    assert_eq!(CloudASRSupport::parse_wav_pcm16(&bad_fmt), None);

    // 1. Aliyun compatible vs native routing.
    let (ali_url, ali_reqs) = spawn_mock_server(|req| {
        if req.target.contains("multimodal-generation") {
            MockResponse::json(200, json!({"output": {"sentences": [{"text": "原生"}, {"text": "成功"}]}}))
        } else {
            MockResponse::json(200, json!({"choices": [{"message": {"content": "兼容成功"}}]}))
        }
    })
    .await;
    let creds = ResolvedCloudCredentials::new(Some("sk-ali-secret".into()), None, None, None, "test", "");
    let ali_compat = AliyunQwenASRClient::new(
        ASREngineMode::AliyunQwen.default_config().endpoint,
        "qwen3-asr-flash",
        "",
        true,
        creds.clone(),
        true,
        10.0,
    )
    .with_test_origin(&ali_url);
    assert_eq!(ali_compat.transcribe(&wav_path, &secret_hints, None).await.unwrap().text, "兼容成功");

    let ali_native = AliyunQwenASRClient::new(
        ASREngineMode::AliyunQwen.default_config().endpoint,
        "qwen-audio-3.1-asr-flash",
        "",
        true,
        creds,
        true,
        10.0,
    )
    .with_test_origin(&ali_url);
    assert_eq!(ali_native.transcribe(&wav_path, &secret_hints, None).await.unwrap().text, "原生成功");
    {
        let reqs = ali_reqs.lock().unwrap();
        assert_eq!(reqs[0].target, "/compatible-mode/v1/chat/completions");
        assert_eq!(reqs[1].target, "/api/v1/services/aigc/multimodal-generation/generation");
        for r in reqs.iter() {
            assert!(!String::from_utf8_lossy(&r.body).contains("PRIVATE_HOTWORD_XYZ"));
        }
        let native_body: serde_json::Value = serde_json::from_slice(&reqs[1].body).unwrap();
        let chat_body: serde_json::Value = serde_json::from_slice(&reqs[0].body).unwrap();
        assert!(chat_body["asr_options"].get("language").is_none());
        assert!(native_body["parameters"].get("language_hints").is_none());
        assert_eq!(native_body["parameters"]["sample_rate"], "16000");
    }

    // 2. Volcengine Doubao status code & secret redaction.
    let volc_code = Arc::new(Mutex::new("20000000"));
    let vc = Arc::clone(&volc_code);
    let (volc_url, volc_reqs) = spawn_mock_server(move |_| {
        let code = *vc.lock().unwrap();
        if code == "20000000" {
            MockResponse::json(200, json!({"result": {"text": "豆包你好"}}))
                .with_header("X-Api-Status-Code", "20000000")
        } else {
            MockResponse::text(200, "")
                .with_header("X-Api-Status-Code", code)
                .with_header("X-Api-Message", "bad token volc-secret-999")
        }
    })
    .await;
    let vcreds = ResolvedCloudCredentials::new(
        Some("volc-secret-999".into()),
        Some("app-id-123".into()),
        None,
        None,
        "test",
        "",
    );
    let volc = VolcengineDoubaoASRClient::new(
        ASREngineMode::VolcengineDoubao.default_config().endpoint,
        "volc.bigasr.auc_turbo",
        VolcengineAuthMode::AppKeyPair,
        true,
        "zh",
        vcreds,
        true,
        10.0,
    )
    .with_test_origin(&volc_url);
    assert_eq!(volc.transcribe(&wav_path, &secret_hints, None).await.unwrap().text, "豆包你好");
    assert_eq!(volc_reqs.lock().unwrap()[0].headers.get("x-api-app-key").map(String::as_str), Some("app-id-123"));
    assert_eq!(volc_reqs.lock().unwrap()[0].headers.get("x-api-access-key").map(String::as_str), Some("volc-secret-999"));
    assert!(!String::from_utf8_lossy(&volc_reqs.lock().unwrap()[0].body).contains("PRIVATE_HOTWORD_XYZ"));
    *volc_code.lock().unwrap() = "45000001";
    let verr = volc.transcribe(&wav_path, &[], None).await.unwrap_err();
    match verr {
        ASRError::ServerError(45000001, msg) => assert!(!msg.contains("volc-secret-999") && msg.contains("[REDACTED]")),
        other => panic!("unexpected: {other:?}"),
    }

    // 3. Google Gemini thought:true filtering.
    let (gem_url, gem_reqs) = spawn_mock_server(|_| {
        MockResponse::json(200, json!({
            "candidates": [{"content": {"parts": [
                {"text": "thinking...", "thought": true},
                {"text": "正式转写"}
            ]}}]
        }))
    })
    .await;
    let gcreds = ResolvedCloudCredentials::new(Some("AIza-gem".into()), None, None, None, "test", "");
    let gem = GoogleGeminiASRClient::new(
        ASREngineMode::GoogleGemini.default_config().endpoint,
        "gemini-3.5-flash-lite",
        "",
        gcreds.clone(),
        true,
        10.0,
    )
    .with_test_origin(&gem_url);
    assert_eq!(gem.transcribe(&wav_path, &secret_hints, None).await.unwrap().text, "正式转写");
    {
        let r = &gem_reqs.lock().unwrap()[0];
        assert_eq!(r.headers.get("x-goog-api-key").map(String::as_str), Some("AIza-gem"));
        assert!(!r.target.contains("AIza-gem"));
        let body: serde_json::Value = serde_json::from_slice(&r.body).unwrap();
        let prompt = body["contents"][0]["parts"][0]["text"].as_str().unwrap();
        assert!(prompt.contains("不翻译") && !prompt.contains("主要语种提示"));
        assert!(!String::from_utf8_lossy(&r.body).contains("PRIVATE_HOTWORD_XYZ"));
    }

    // 4. Google Cloud STT WAV PCM16 + alternativeLanguageCodes.
    let (stt_url, stt_reqs) = spawn_mock_server(|_| {
        MockResponse::json(200, json!({"results": [{"alternatives": [{"transcript": "谷歌识别"}]}]}))
    })
    .await;
    let stt = GoogleCloudSTTASRClient::new(
        ASREngineMode::GoogleCloudSTT.default_config().endpoint,
        "default",
        "cmn-Hans-CN",
        gcreds.clone(),
        true,
        10.0,
    )
    .with_test_origin(&stt_url);
    assert_eq!(stt.transcribe(&wav_path, &secret_hints, None).await.unwrap().text, "谷歌识别");
    {
        let r = &stt_reqs.lock().unwrap()[0];
        let body: serde_json::Value = serde_json::from_slice(&r.body).unwrap();
        assert_eq!(body["config"]["encoding"], "LINEAR16");
        assert_eq!(body["config"]["sampleRateHertz"], 16000);
        assert_eq!(body["config"]["alternativeLanguageCodes"], json!(["en-US", "ja-JP"]));
        assert!(!String::from_utf8_lossy(&r.body).contains("PRIVATE_HOTWORD_XYZ"));
    }

    // 5. Deepgram.
    let (dg_url, dg_reqs) = spawn_mock_server(|_| {
        MockResponse::json(200, json!({"results": {"channels": [{"alternatives": [{"transcript": "deepgram ok"}]}]}}))
    })
    .await;
    let dg = DeepgramASRClient::new(
        ASREngineMode::Deepgram.default_config().endpoint,
        "nova-3",
        "multi",
        true,
        gcreds,
        true,
        10.0,
    )
    .with_test_origin(&dg_url)
    .preferring_simplified(true);
    assert_eq!(dg.transcribe(&wav_path, &secret_hints, None).await.unwrap().text, "deepgram ok");
    assert_eq!(dg_reqs.lock().unwrap()[0].headers.get("authorization").map(String::as_str), Some("Token AIza-gem"));
    assert!(dg_reqs.lock().unwrap()[0].target.contains("smart_format=true"));
    assert!(dg_reqs.lock().unwrap()[0].target.contains("language=multi&smart_format=true&language_hint=zh-CN&language_hint=en"));

    // 6. OpenAICompatibleCloud loopback without key or consent.
    let (oa_url, oa_reqs) = spawn_mock_server(|_| MockResponse::json(200, json!({"text": "本机兼容"}))).await;
    let oa = OpenAICompatibleASRClient::new(
        format!("{oa_url}/v1/audio/transcriptions"),
        "whisper-1",
        "OPENAI_API_KEY",
        false,
        10.0,
        "Custom",
        Some("zh".into()),
        None,
        true,
        None,
    );
    assert_eq!(oa.engine_location(), EngineLocation::Local);
    let oa_res = oa.transcribe(&wav_path, &secret_hints, None).await.unwrap();
    assert_eq!(oa_res.text, "本机兼容");
    assert_eq!(oa_res.location, EngineLocation::Local);
    assert!(!oa_reqs.lock().unwrap()[0].headers.contains_key("authorization"));
    assert!(!String::from_utf8_lossy(&oa_reqs.lock().unwrap()[0].body).contains("PRIVATE_HOTWORD_XYZ"));

    // 7. Error edge cases: Gemini `..`, OpenAI non-loopback no-consent, OpenAI redirect, Volcengine missing header.
    let bad_gem = GoogleGeminiASRClient::new(
        ASREngineMode::GoogleGemini.default_config().endpoint,
        "../secret",
        "zh",
        ResolvedCloudCredentials::new(Some("k".into()), None, None, None, "t", ""),
        true,
        10.0,
    );
    assert!(matches!(bad_gem.transcribe(&wav_path, &[], None).await, Err(ASRError::InvalidEndpoint(_))));

    let unconsented_oa = OpenAICompatibleASRClient::new(
        ASREngineMode::OpenAI.default_config().endpoint,
        "whisper-1",
        "OPENAI_API_KEY",
        false,
        10.0,
        "OpenAI",
        None,
        None,
        false,
        Some(ASREngineMode::OpenAI),
    );
    assert_eq!(
        unconsented_oa.transcribe(&wav_path, &[], None).await,
        Err(ASRError::ExternalUploadDisabled)
    );

    let (oa_redir, _) = spawn_mock_server(|_| {
        MockResponse::text(302, "").with_header("Location", "https://example.invalid/steal")
    })
    .await;
    let redir_oa = OpenAICompatibleASRClient::new(
        format!("{oa_redir}/v1/audio/transcriptions"),
        "whisper-1",
        "",
        false,
        10.0,
        "Custom",
        None,
        None,
        true,
        None,
    );
    assert!(matches!(redir_oa.transcribe(&wav_path, &[], None).await, Err(ASRError::ServerError(302, _))));

    let (volc_no_hdr, _) = spawn_mock_server(|_| MockResponse::json(200, json!({"result": {"text": "x"}}))).await;
    let v_bad = VolcengineDoubaoASRClient::new(
        ASREngineMode::VolcengineDoubao.default_config().endpoint,
        "volc.bigasr.auc_turbo",
        VolcengineAuthMode::ApiKey,
        true,
        "zh",
        ResolvedCloudCredentials::new(Some("k".into()), None, None, None, "t", ""),
        true,
        10.0,
    )
    .with_test_origin(&volc_no_hdr);
    assert_eq!(v_bad.transcribe(&wav_path, &[], None).await, Err(ASRError::InvalidResponse));
}

#[tokio::test]
async fn test_pipeline_privacy_and_rewrite() {
    let _read_guard = I18N_LOCK.read().unwrap();
    let dir = TempDir::new("pipeline");
    let store = Arc::new(Mutex::new(LexiconStore::open(Some(dir.path().to_path_buf()), true)));
    {
        let mut g = store.lock().unwrap();
        g.settings.asr_mode = ASREngineMode::OpenAICompatibleCloud;
        g.settings.rewrite_mode = RewriteEngineMode::OpenAICompatibleLLM;
    }
    let keychain = Arc::new(InMemorySecretStore::new());
    keychain.set(ASREngineMode::OpenAI, false, "sk-kc").unwrap();
    let pipeline = DictationPipeline::new(Arc::clone(&store), Some(keychain));
    pipeline.session_store().set(ASREngineMode::Groq, false, "gsk-sess").unwrap();

    assert_eq!(pipeline.make_asr_client(Some("1password.exe"), None, false).engine_location(), EngineLocation::Local);
    assert_eq!(pipeline.make_asr_client(Some("com.apple.Terminal"), None, false).engine_location(), EngineLocation::Local);
    assert_eq!(pipeline.make_asr_client(Some("notepad.exe"), None, false).engine_location(), EngineLocation::Cloud);

    let mut req = ProcessTextRequest::new("测试");
    req.active_bundle_id = "1password.exe".to_string();
    let session = pipeline.process_text(req).await;
    assert!(session.is_private_app);
    assert_eq!(session.rewrite_engine_label, ui_text("本地安全规则"));

    // Credentials resolution (metadata_only vs full).
    let meta = pipeline.resolve_credentials(ASREngineMode::OpenAI, None, true);
    assert!(meta.has_primary && meta.primary.is_none());
    let full = pipeline.resolve_credentials(ASREngineMode::OpenAI, None, false);
    assert_eq!(full.primary.as_deref(), Some("sk-kc"));
    let mut groq_cfg = ASREngineMode::Groq.default_config();
    groq_cfg.credential_mode = CredentialStorageMode::SessionOnly;
    let groq_full = pipeline.resolve_credentials(ASREngineMode::Groq, Some(&groq_cfg), false);
    assert_eq!(groq_full.primary.as_deref(), Some("gsk-sess"));

    // Loopback LLM rewriter works without key & without external flag, private app bypasses.
    let (llm_url, _) = spawn_mock_server(|_| {
        MockResponse::json(200, json!({"choices": [{"message": {"content": "润色结果"}}]}))
    })
    .await;
    let mut r_settings = AppSettings::default();
    r_settings.remote_llm_endpoint = format!("{llm_url}/v1/chat/completions");
    r_settings.allow_external_text_polish = false;
    let rewriter = OpenAICompatibleLLMRewriteProvider::new(r_settings);
    let bypassed = rewriter.rewrite("hi", SceneMode::General, &[], "keepassxc.exe").await.unwrap().unwrap();
    assert!(bypassed.bypassed_for_privacy);
    let ok = rewriter.rewrite("hi", SceneMode::General, &[], "notepad.exe").await.unwrap().unwrap();
    assert_eq!(ok.text, "润色结果");

    // transcribe_and_process with loopback OpenAICompatibleCloud never sends lexicon context_hints.
    let (asr_url, asr_reqs) = spawn_mock_server(|_| MockResponse::json(200, json!({"text": "嗯，发到 Git Hub"}))).await;
    {
        let mut g = store.lock().unwrap();
        g.settings.rewrite_mode = RewriteEngineMode::LocalRules;
        g.upsert_entry(LexiconEntry::new("SUPER_SECRET_USER_TERM"));
        let mut cfg = ASREngineMode::OpenAICompatibleCloud.default_config();
        cfg.endpoint = format!("{asr_url}/v1/audio/transcriptions");
        g.settings.set_cloud_config(ASREngineMode::OpenAICompatibleCloud, cfg);
        g.settings.asr_mode = ASREngineMode::OpenAICompatibleCloud;
    }
    let wav = dir.path().join("pipe.wav");
    fs::write(&wav, make_pcm16_wav(16_000, 1, &[0u8; 64])).unwrap();
    let t_session = pipeline.transcribe_and_process(TranscribeRequest::new(&wav)).await.unwrap();
    assert!(t_session.edited_text.contains("GitHub"));
    assert!(!String::from_utf8_lossy(&asr_reqs.lock().unwrap()[0].body).contains("SUPER_SECRET_USER_TERM"));

    // UiPreferences serde round-trip.
    let prefs = UiPreferences {
        github_invitation_shown: true,
        interface_language: InterfaceLanguage::Ja,
        automatically_check_for_updates: false,
        last_release_check: Some(Utc::now()),
        cached_release: None,
        learning_doubts_asked_at: None,
    };
    let pj = serde_json::to_string(&prefs).unwrap();
    let pb: UiPreferences = serde_json::from_str(&pj).unwrap();
    assert_eq!(pb.interface_language, InterfaceLanguage::Ja);
    assert!(!pb.automatically_check_for_updates);
    assert!(pb.last_release_check.is_some());
}

// MARK: - Local Install

#[test]
fn test_local_install_validation_and_discovery() {
    let root = TempDir::new("local-install");
    let lad = root.path().join("LocalAppData");
    let home = root.path().join("Home");

    let valid_model = root.path().join("custom-model");
    fs::create_dir_all(&valid_model).unwrap();
    fs::write(valid_model.join("config.json"), r#"{"model_type":"qwen3_asr","architectures":["Qwen3ASRForConditionalGeneration"]}"#).unwrap();
    fs::write(valid_model.join("model.safetensors"), b"\x10\x00\x00\x00\x00\x00\x00\x00{\"w\":{}}").unwrap();
    assert!(is_valid_model_dir(&valid_model));

    // Git LFS pointer (< 200 bytes) rejected.
    let lfs_model = root.path().join("lfs-model");
    fs::create_dir_all(&lfs_model).unwrap();
    fs::write(lfs_model.join("config.json"), r#"{"model_type":"qwen3_asr"}"#).unwrap();
    fs::write(
        lfs_model.join("model.safetensors"),
        "version https://git-lfs.github.com/spec/v1\noid sha256:abc\nsize 1234\n",
    )
    .unwrap();
    assert!(!is_valid_model_dir(&lfs_model));

    // Non-qwen model rejected.
    let whisper_model = root.path().join("whisper");
    fs::create_dir_all(&whisper_model).unwrap();
    fs::write(whisper_model.join("config.json"), r#"{"model_type":"whisper"}"#).unwrap();
    fs::write(whisper_model.join("model.safetensors"), b"12345678").unwrap();
    assert!(!is_valid_model_dir(&whisper_model));

    // Missing shard rejected, present shard accepted.
    let sharded = root.path().join("sharded");
    fs::create_dir_all(&sharded).unwrap();
    fs::write(sharded.join("config.json"), r#"{"model_type":"qwen3_asr"}"#).unwrap();
    fs::write(sharded.join("model-00001-of-00002.safetensors"), b"12345678").unwrap();
    fs::write(
        sharded.join("model.safetensors.index.json"),
        r#"{"weight_map":{"a":"model-00001-of-00002.safetensors","b":"model-00002-of-00002.safetensors"}}"#,
    )
    .unwrap();
    assert!(!is_valid_model_dir(&sharded));
    fs::write(sharded.join("model-00002-of-00002.safetensors"), b"12345678").unwrap();
    assert!(is_valid_model_dir(&sharded));

    // Venv discovery + save_selected_model_in.
    let venv = lad.join("QingYuIME").join("LocalASR").join(".venv");
    fs::create_dir_all(venv.join("Scripts")).unwrap();
    fs::write(venv.join("Scripts").join("python.exe"), b"").unwrap();
    fs::create_dir_all(venv.join("Lib").join("site-packages").join("qwen_asr")).unwrap();
    assert!(LocalASRInstallation::save_selected_model_in(&lad, &lfs_model).is_err());
    LocalASRInstallation::save_selected_model_in(&lad, &valid_model).unwrap();

    let found = LocalASRInstallation::discover_in(Some(&lad), Some(&home));
    assert!(found.is_complete());
    assert_eq!(found.model.as_deref(), Some(valid_model.as_path()));
    assert_eq!(found.python.as_deref(), Some(venv.join("Scripts").join("python.exe").as_path()));

    let prompt = setup_prompt();
    assert!(prompt.contains("pip install qwen-asr"));
    assert!(prompt.contains("qingyu_local_win.py"));
    assert!(!prompt.contains("/Users/"));
}

#[test]
fn sense_voice_setup_is_independent_of_qwen() {
    let prompt = sense_voice_setup_prompt();
    assert!(prompt.contains(&format!("{LOCAL_ASR_GUIDE_URL}#sensevoice")));
    assert!(prompt.contains("SenseVoice") && prompt.contains("18413"));
    assert!(!prompt.contains("18412") && !prompt.contains("qingyu_local_win.py"));
    assert!(!prompt.contains('\n'));
    assert!(SENSE_VOICE_MODEL_URL.contains("sense-voice"));
    assert_ne!(SENSE_VOICE_MODEL_URL, MODEL_DOWNLOAD_URL);
}

#[test]
fn paraformer_setup_is_independent_of_other_models() {
    let prompt = paraformer_setup_prompt();
    assert!(prompt.contains(&format!("{LOCAL_ASR_GUIDE_URL}#paraformer")));
    assert!(prompt.contains("Paraformer") && prompt.contains("18415"));
    assert!(!prompt.contains("SenseVoice") && !prompt.contains("qingyu_local_win.py") && !prompt.contains('\n'));
    assert!(PARAFORMER_MODEL_URL.contains("paraformer-zh-small"));
}

#[test]
fn tiny_asr_setup_is_independent_of_other_models() {
    let prompt = tiny_asr_setup_prompt();
    assert!(prompt.contains(&format!("{LOCAL_ASR_GUIDE_URL}#tinyasr")));
    assert!(prompt.contains("TinyASR") && prompt.contains("18416"));
    assert!(!prompt.contains("SenseVoice") && !prompt.contains("qingyu_local_win.py") && !prompt.contains('\n'));
    assert!(TINY_ASR_MODEL_URL.contains("TelegramMessenger/TinyASR"));
}

// MARK: - HUD Position & Update Check

#[test]
fn test_hud_position_default_roundtrip_and_clamp() {
    let work = ScreenRect::new(0.0, 0.0, 1920.0, 1040.0);
    let default_frame = HUDPosition::frame_for(400.0, 100.0, work, None);
    assert_eq!(default_frame.x, 760.0);
    assert_eq!(default_frame.bottom(), 1040.0 - 64.0);

    // Secondary monitor with offset origin.
    let monitor2 = ScreenRect::new(1920.0, 100.0, 1280.0, 720.0);
    let pos = HUDPosition::from_frame(ScreenRect::new(2800.0, 150.0, 300.0, 80.0), monitor2, Some(2));
    assert_eq!(pos.display_id, Some(2));
    let restored = HUDPosition::frame_for(300.0, 80.0, monitor2, Some(&pos));
    assert_eq!(restored.x, 2800.0);
    assert_eq!(restored.y, 150.0);

    // Out-of-bounds clamps inside work area.
    let clamped = HUDPosition::frame_for(
        400.0,
        100.0,
        work,
        Some(&HUDPosition { display_id: None, x_frac: 5.0, y_frac: -2.0 }),
    );
    assert_eq!(clamped.x, 1520.0);
    assert_eq!(clamped.y, 0.0);

    // Tiny work area clamps default margin to top.
    let tiny = ScreenRect::new(0.0, 0.0, 300.0, 80.0);
    let tf = HUDPosition::frame_for(400.0, 100.0, tiny, None);
    assert_eq!(tf.x, 0.0);
    assert_eq!(tf.y, 0.0);
}

#[tokio::test]
async fn test_update_check_semver_and_mock_api() {
    assert!(SemVer::parse("v0.6.1").unwrap() > SemVer::parse("0.6.0").unwrap());
    assert!(SemVer::parse("1.0.0").unwrap() > SemVer::parse("0.99.9").unwrap());
    assert_eq!(SemVer::parse("v0.6"), None);
    assert_eq!(SemVer::parse("v0.6.0-beta.1"), None);

    let now = Utc::now();
    assert!(should_auto_check(None, now));
    assert!(!should_auto_check(Some(now - Duration::hours(12)), now));
    assert!(should_auto_check(Some(now - Duration::hours(25)), now));

    let mode = Arc::new(Mutex::new("ok"));
    let m = Arc::clone(&mode);
    let (api_url, _) = spawn_mock_server(move |_| match *m.lock().unwrap() {
        "ok" => MockResponse::json(200, json!({
            "tag_name": "v0.7.0",
            "prerelease": false,
            "draft": false,
            "body": "Notes",
            "assets": [
                {"name": "QingYu-0.7.0.dmg", "browser_download_url": "https://example.com/a.dmg"},
                {"name": "QingYu-0.7.0-win-x64.zip", "browser_download_url": "https://example.com/a.zip"},
                {"name": "QingYu-0.7.0-setup.exe", "browser_download_url": "https://example.com/a.exe"}
            ]
        })),
        "draft" => MockResponse::json(200, json!({"tag_name": "v0.8.0", "prerelease": false, "draft": true})),
        "pre" => MockResponse::json(200, json!({"tag_name": "v0.8.0", "prerelease": true, "draft": false})),
        _ => MockResponse::text(302, "").with_header("Location", "https://example.com/elsewhere"),
    })
    .await;

    let rel = check_latest_release(Some(&api_url)).await.unwrap().unwrap();
    assert!(rel.is_newer_than("0.6.0"));
    assert!(!rel.is_newer_than("0.7.0"));
    assert_eq!(rel.preferred_windows_asset().unwrap().name, "QingYu-0.7.0-setup.exe");

    *mode.lock().unwrap() = "draft";
    assert_eq!(check_latest_release(Some(&api_url)).await.unwrap(), None);
    *mode.lock().unwrap() = "pre";
    assert_eq!(check_latest_release(Some(&api_url)).await.unwrap(), None);
    *mode.lock().unwrap() = "redir";
    assert!(matches!(check_latest_release(Some(&api_url)).await, Err(UpdateCheckError::HttpStatus(302))));
}

#[test]
fn test_sha256_and_checksums_parser() {
    assert_eq!(
        sha256_hex(b""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(
        sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    let mut h = Sha256Hasher::new();
    let msg = b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq";
    h.update(&msg[..13]);
    h.update(&msg[13..]);
    assert_eq!(
        h.finalize_hex(),
        "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
    );

    let sums = "40ed1a77e2d818e54c5bed660dd444637af8d3fe034526b44a7fa81cecc2528d  QingYu-v0.6.2-arm64.dmg\n\
                E6C8A7B5E8C1FF38DDE5ACFDB7BA733387552B1A1B453FFD314DF74D0DDA2291 *./QingYu-v0.6.2-win-x64-setup.exe\n\
                short  bad.exe\n";
    assert_eq!(
        parse_sha256_sums(sums, "QingYu-v0.6.2-win-x64-setup.exe").as_deref(),
        Some("e6c8a7b5e8c1ff38dde5acfdb7ba733387552b1a1b453ffd314df74d0dda2291")
    );
    assert_eq!(parse_sha256_sums(sums, "bad.exe"), None);
    assert_eq!(parse_sha256_sums(sums, "missing.exe"), None);
}

#[tokio::test]
async fn test_download_and_verify_asset_ok_and_mismatch() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let payload = vec![0x5Au8; 140_000];
    let good_hash = sha256_hex(&payload);
    let good_sums = format!("{good_hash}  QingYu-v0.7.0-win-x64-setup.exe\n");
    let bad_sums = "0000000000000000000000000000000000000000000000000000000000000000  QingYu-v0.7.0-win-x64-setup.exe\n".to_string();

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let payload_srv = payload.clone();
    let server = tokio::spawn(async move {
        for _ in 0..4 {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 2048];
            let n = sock.read(&mut buf).await.unwrap();
            let req = String::from_utf8_lossy(&buf[..n]);
            let path = req.split_whitespace().nth(1).unwrap_or("/");
            let body: Vec<u8> = match path {
                "/good.txt" => good_sums.as_bytes().to_vec(),
                "/bad.txt" => bad_sums.as_bytes().to_vec(),
                "/setup.exe" => payload_srv.clone(),
                _ => b"nope".to_vec(),
            };
            let status = if matches!(path, "/good.txt" | "/bad.txt" | "/setup.exe") {
                "200 OK"
            } else {
                "404 Not Found"
            };
            let header = format!(
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            sock.write_all(header.as_bytes()).await.unwrap();
            sock.write_all(&body).await.unwrap();
        }
    });

    let dir = std::env::temp_dir().join(format!("qy-upd-test-{}", Uuid::new_v4()));
    let dest = dir.join("QingYu-v0.7.0-win-x64-setup.exe");
    let mut progress_seen = 0usize;
    download_and_verify_asset(
        &format!("http://{addr}/setup.exe"),
        "QingYu-v0.7.0-win-x64-setup.exe",
        &format!("http://{addr}/good.txt"),
        &dest,
        true,
        |_, _| progress_seen += 1,
    )
    .await
    .unwrap();
    assert_eq!(std::fs::read(&dest).unwrap(), payload);
    assert!(progress_seen >= 2);

    let dest2 = dir.join("bad-setup.exe");
    let err = download_and_verify_asset(
        &format!("http://{addr}/setup.exe"),
        "QingYu-v0.7.0-win-x64-setup.exe",
        &format!("http://{addr}/bad.txt"),
        &dest2,
        true,
        |_, _| {},
    )
    .await
    .unwrap_err();
    assert!(matches!(err, UpdateCheckError::ChecksumMismatch));
    assert!(!dest2.exists());
    assert!(!dir.join("bad-setup.exe.part").exists());

    server.await.unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn effective_timeout_scales_only_above_thirty_seconds() {
    assert_eq!(CloudASRSupport::effective_timeout(25.0, 0), 25.0);
    assert_eq!(CloudASRSupport::effective_timeout(25.0, 32_000 * 30), 25.0);
    assert_eq!(CloudASRSupport::effective_timeout(25.0, 32_000 * 60), 40.0);
    assert_eq!(CloudASRSupport::effective_timeout(25.0, 32_000 * 180), 100.0);
    assert_eq!(CloudASRSupport::effective_timeout(25.0, 32_000 * 1000), 510.0);
    assert_eq!(CloudASRSupport::effective_timeout(25.0, 32_000 * 3600), 600.0);
    // Never shrink an explicit user/test timeout below its configured value.
    assert_eq!(CloudASRSupport::effective_timeout(3.0, 1024), 3.0);
    assert_eq!(CloudASRSupport::effective_timeout(420.0, 32_000 * 600), 600.0);
}

#[test]
fn pending_draft_round_trip_and_sanitizes_invalid_files() {
    let dir = std::env::temp_dir().join(format!("qingyu-draft-test-{}", Uuid::new_v4().simple()));
    let store = LexiconStore::open(Some(dir.clone()), false);
    assert_eq!(store.load_pending_draft(), None);

    let draft = PendingDraft {
        text: "明天下午三点半开会。".to_string(),
        raw_text: "明天下午三点半开会".to_string(),
        active_app_name: "Notepad".to_string(),
        scene: SceneMode::General,
        style: CandidateStyle::Polished,
        asr_engine_label: "本机 Qwen3-ASR 0.6B".to_string(),
        engine_location: EngineLocation::Local,
        asr_latency_ms: 820,
    };
    assert!(store.save_pending_draft(&draft));
    assert_eq!(store.load_pending_draft(), Some(draft));
    store.clear_pending_draft();
    assert_eq!(store.load_pending_draft(), None);

    let path = dir.join("pending-draft.json");
    std::fs::write(&path, b"{not valid json").unwrap();
    assert_eq!(store.load_pending_draft(), None);
    assert!(!path.exists(), "corrupt draft file must be removed");

    std::fs::write(&path, vec![b'x'; 300 * 1024]).unwrap();
    assert_eq!(store.load_pending_draft(), None);
    assert!(!path.exists(), "oversized draft file must be removed");

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn local_asr_reports_connect_failure_as_unavailable_not_timeout() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let dead_url = format!("http://{}", listener.local_addr().unwrap());
    drop(listener);
    let wav = std::env::temp_dir().join(format!("qingyu-dead-{}.wav", Uuid::new_v4().simple()));
    std::fs::write(&wav, b"RIFF0000WAVE").unwrap();

    let client = LocalQwenASRClient::new(&dead_url, 3.0, false);
    let started = std::time::Instant::now();
    let err = client.transcribe(&wav, &[], Some("zh")).await.unwrap_err();
    assert!(started.elapsed() < std::time::Duration::from_secs(2));
    assert!(matches!(err, ASRError::ServiceUnavailable(_)), "got {err:?}");
    let health = client.check_health().await;
    assert_eq!(health.local_state, Some(LocalServiceState::Offline));

    let _ = std::fs::remove_file(&wav);
}

#[test]
fn loopback_connect_timeout_allows_localhost_happy_eyeballs() {
    use std::time::Duration;
    for (raw, expected_ms) in [
        ("http://127.0.0.1:8412", 300),
        ("http://[::1]:8412", 300),
        ("http://localhost:8412", 1000),
        ("http://LOCALHOST:18412", 1000),
    ] {
        let url = Url::parse(raw).unwrap();
        assert_eq!(
            LocalQwenASRClient::connect_timeout_for(&url),
            Duration::from_millis(expected_ms),
            "{raw}"
        );
    }
}

#[tokio::test]
async fn localhost_reaches_ipv4_only_mock_server() {
    let (url, _reqs) = spawn_mock_server(|req| {
        if req.target == "/health" {
            MockResponse::text(200, "ok")
        } else {
            MockResponse::json(200, json!({"service": "tarobot-qwen3-asr", "format": 1, "modelPresent": true}))
        }
    })
    .await;
    let port = Url::parse(&url).unwrap().port().unwrap();
    let client = LocalQwenASRClient::new(format!("http://localhost:{port}"), 3.0, false);
    let health = client.check_health().await;
    assert_eq!(health.local_state, Some(LocalServiceState::Shared));
}

#[test]
fn ai_polish_presets_migration_and_eval_cases() {
    let catalog = RewritePresetCatalog::shared();
    assert_eq!(catalog.presets.len(), 11);
    assert_eq!(catalog.online_presets().len(), 6);
    assert_eq!(catalog.local_presets().len(), 4);
    assert_eq!(catalog.custom_preset().id, "custom");

    let qwen = catalog.preset("aliyunQwen");
    assert_eq!(qwen.default_model, "qwen3.8-flash");
    assert_eq!(
        qwen.suggested_models,
        vec!["qwen3.8-flash", "qwen-flash", "qwen-plus"]
    );
    assert!(qwen.model_note.as_deref().unwrap_or("").contains("qwen-flash"));

    let gemini = catalog.preset("googleGemini");
    assert_eq!(gemini.reusable_asr(), Some(ASREngineMode::GoogleGemini));
    let gemini_note = gemini.model_note.as_deref().unwrap_or("");
    assert!(gemini_note.contains("gemini-3.5-flash-lite"));
    assert!(gemini_note.contains("gemini-4-helium"));
    assert_eq!(
        gemini.resolved_body_patch("gemini-3.5-flash-lite").get("reasoning_effort"),
        Some(&json!("minimal"))
    );
    assert_eq!(
        gemini.resolved_body_patch("gemini-3.8-flash-001").get("reasoning_effort"),
        Some(&json!("low"))
    );
    assert_eq!(
        gemini.resolved_body_patch("gemini-4-neon").get("reasoning_effort"),
        Some(&json!("low"))
    );
    assert_eq!(
        gemini.resolved_body_patch("gemini-4-helium").get("reasoning_effort"),
        Some(&json!("low"))
    );
    assert_eq!(
        gemini.resolved_body_patch("gemini-2.5-flash").get("reasoning_effort"),
        Some(&json!("minimal"))
    );
    assert_eq!(
        gemini.resolved_body_patch("gemini-2.5-flash-lite").get("reasoning_effort"),
        Some(&json!("none"))
    );
    assert_eq!(catalog.preset("volcengineDoubao").reusable_asr(), None);
    assert_eq!(
        catalog.preset("llamaCpp").probe.as_ref().unwrap().ports,
        vec![8080, 9931]
    );
    assert_eq!(catalog.preset("openai").default_model, "gpt-5.6-luna");
    assert_eq!(catalog.preset("groq").default_model, "openai/gpt-oss-20b");

    // Legacy migration & per-preset isolation.
    let legacy: AppSettings = serde_json::from_str(
        r#"{
            "rewriteMode": "openAICompatibleLLM",
            "allowExternalTextPolish": true,
            "remoteLLMEndpoint": "https://dashscope.aliyuncs.com/compatible-mode/v1/chat/completions",
            "remoteLLMModel": "qwen-turbo",
            "remoteLLMKeyEnvVar": "MY_QWEN_KEY"
        }"#,
    )
    .unwrap();
    assert!(legacy.ai_polish_enabled);
    assert_eq!(legacy.rewrite_preset_id, "aliyunQwen");
    let qwen_cfg = legacy.rewrite_config(Some("aliyunQwen"));
    assert_eq!(qwen_cfg.model, "qwen3.8-flash");
    assert_eq!(qwen_cfg.credential_mode, CredentialStorageMode::Environment);
    assert_eq!(qwen_cfg.api_key_env_var, "MY_QWEN_KEY");

    // Clearing endpoint preserves empty string while effective_rewrite_endpoint falls back to preset.
    let mut ep_s = AppSettings::default();
    let mut ds_empty = ep_s.rewrite_config(Some("deepseek"));
    ds_empty.endpoint.clear();
    ep_s.set_rewrite_config(ds_empty, Some("deepseek"));
    assert_eq!(ep_s.rewrite_config(Some("deepseek")).endpoint, "");
    assert_eq!(
        ep_s.effective_rewrite_endpoint(Some("deepseek"), None),
        "https://api.deepseek.com/chat/completions"
    );

    let mut s = AppSettings::default();
    let mut ds = s.rewrite_config(Some("deepseek"));
    ds.model = "deepseek-v4-pro".to_string();
    ds.extra_body_json = r#"{"top_p": 0.8}"#.to_string();
    s.set_rewrite_config(ds, Some("deepseek"));
    s.select_rewrite_preset("googleGemini");
    let mut gm = s.rewrite_config(Some("googleGemini"));
    gm.reuse_asr_key = true;
    s.set_rewrite_config(gm, Some("googleGemini"));
    s.select_rewrite_preset("deepseek");
    assert_eq!(s.rewrite_config(Some("deepseek")).model, "deepseek-v4-pro");
    assert!(s.rewrite_config(Some("googleGemini")).reuse_asr_key);

    // Shared eval dataset for relaxed LLM accuracy guard.
    let eval_path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../eval/llm_polish_quality_cases.json");
    let raw_eval: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&eval_path).unwrap()).unwrap();
    let cases = raw_eval["cases"].as_array().unwrap();
    assert!(cases.len() >= 35);
    for item in cases {
        let id = item["id"].as_str().unwrap();
        let orig = item["original"].as_str().unwrap();
        let rep = item["replacement"].as_str().unwrap();
        let expect_pass = item["expectPass"].as_bool().unwrap();
        let intensity: RewriteIntensity = item
            .get("intensity")
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .unwrap_or(RewriteIntensity::Natural);
        let tone: RewriteToneStyle = item
            .get("toneStyle")
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .unwrap_or(RewriteToneStyle::None);
        let note = ChineseFormatter::llm_rewrite_quality_note_with_options(orig, rep, intensity, tone);
        if expect_pass {
            assert!(note.is_none(), "expected PASS for {id}, got: {note:?}");
        } else {
            assert!(note.is_some(), "expected REJECT for {id}, but passed");
        }
    }

    // Decoupled LLM adoption & candidate styling.
    let def = AppSettings::default();
    assert!(!def.auto_apply_high_risk_edits);
    let raw = "那个，预算大概十五万左右，不然的话到时候讨论不完。";
    let good = "预算约 15 万元，否则届时讨论不完。";
    let out = ChineseFormatter::format(raw, SceneMode::General, &def, &[], Some(good));
    assert_eq!(out.primary_style, CandidateStyle::AiPolished);
    assert_eq!(out.primary_text, good);
    assert!(out.candidates.iter().any(|c| c.style == CandidateStyle::Polished && c.text != good));

    // Active homophone edit layers on top of an accepted LLM rewrite.
    let mut edits = out.edits.clone();
    edits.push(TextEditItem::new(
        "homo-1",
        EditKind::Homophone,
        EditRisk::High,
        "讨论不完",
        "讨论完毕",
        "同音词",
        true,
        None,
        false,
    ));
    assert_eq!(
        ChineseFormatter::recompute_text(raw, &edits, &def, SceneMode::General),
        "预算约 15 万元，否则届时讨论完毕。"
    );

    // A usable reply is accepted even when the amount or length changes.
    let bad = "预算约 50 万元，否则届时讨论不完。";
    let passed_by_default = ChineseFormatter::format(raw, SceneMode::General, &def, &[], Some(bad));
    assert_eq!(passed_by_default.primary_style, CandidateStyle::AiPolished);
    assert_eq!(passed_by_default.primary_text, bad);
    let punct_only = ChineseFormatter::format(raw, SceneMode::General, &def, &[], Some("。。。"));
    assert_ne!(punct_only.primary_style, CandidateStyle::AiPolished);
}

#[tokio::test]
async fn counseling_tone_round_trips_and_uses_one_request() {
    let tone = RewriteToneStyle::Counseling;
    let mut settings = AppSettings::default();
    assert_eq!(settings.rewrite_tone_style, RewriteToneStyle::None);
    settings.rewrite_tone_style = tone;
    let data = serde_json::to_value(&settings).unwrap();
    assert_eq!(data["rewriteToneStyle"], "counseling");
    assert_eq!(serde_json::from_value::<AppSettings>(data).unwrap().rewrite_tone_style, tone);
    let guidance = tone.prompt_guidance().unwrap();
    let (input, output) = tone.few_shot_example().unwrap();
    assert!(guidance.contains("人本") && guidance.contains("EFT"));
    for tier in RewriteIntensity::ALL {
        let messages = |style| {
            build_rewrite_messages_full("我还没准备好。", SceneMode::Chat, &[], tier, style, "保留第一人称")
        };
        let prompt = messages(tone);
        let rows = prompt.as_array().unwrap();
        let warm = messages(RewriteToneStyle::Warm);
        assert_eq!(rows.len(), warm.as_array().unwrap().len());
        assert!(rows[0]["content"].as_str().unwrap().contains(guidance));
        assert_eq!(rows[rows.len() - 2]["content"], output);
        assert!(rows.last().unwrap()["content"].as_str().unwrap().contains("保留第一人称"));
        assert!(!warm.to_string().contains("EFT"));
        assert!(ChineseFormatter::llm_rewrite_quality_note_with_options(input, output, tier, tone).is_none());
    }
    let (url, calls) = spawn_mock_server(|_| {
        MockResponse::json(200, json!({"choices": [
            {"finish_reason": "stop", "message": {"content": "我想先缓一缓，明天再聊。"}}
        ]}))
    }).await;
    let preset = RewritePresetCatalog::shared().custom_preset().clone();
    let mut cfg = preset.default_config();
    cfg.endpoint = format!("{url}/v1/chat/completions");
    cfg.model = "local-test".into();
    let mut provider = OpenAICompatibleLLMRewriteProvider::from_resolved(
        preset, cfg, None, false, vec![], std::time::Duration::from_secs(5),
    );
    provider.tone_style = tone;
    let output = provider.rewrite("我想，嗯，先缓一缓，明天再聊。", SceneMode::Chat, &[], "test.exe")
        .await.unwrap().unwrap();
    assert_eq!(output.text, "我想先缓一缓，明天再聊。");
    let requests = calls.lock().unwrap();
    assert_eq!(requests.len(), 1);
    assert!(String::from_utf8_lossy(&requests[0].body).contains("EFT"));
}

#[tokio::test]
async fn ai_polish_mock_server_retry_errors_probe_and_ddc() {
    let _read_guard = I18N_LOCK.read().unwrap();
    reset_thinking_patch_cache();

    // 1. Progressive HTTP 400 drops thinking patch first, then temperature, and caches both;
    //    `stream: false` is always enforced even when extra_body_json contains `"stream": true`.
    let (url, reqs) = spawn_mock_server(|req| {
        let body: serde_json::Value = serde_json::from_slice(&req.body).unwrap_or(serde_json::Value::Null);
        assert_eq!(body.get("stream"), Some(&json!(false)));
        if body.get("thinking").is_some() {
            MockResponse::json(400, json!({"error": "unknown field thinking"}))
        } else if body.get("temperature").is_some() {
            MockResponse::json(400, json!({"error": "unsupported temperature"}))
        } else {
            MockResponse::json(
                200,
                json!({"choices": [{"finish_reason": "stop", "message": {"content": "<think>hmm</think>\n整理完成", "reasoning_content": "hmm"}}]}),
            )
        }
    })
    .await;
    let endpoint = format!("{url}/v1/chat/completions");
    let preset = RewritePresetCatalog::shared().preset("deepseek").clone();
    let mut cfg = preset.default_config();
    cfg.endpoint = endpoint.clone();
    cfg.model = "deepseek-flash".to_string();
    cfg.extra_body_json = r#"{"stream": true}"#.to_string();
    let rewriter = OpenAICompatibleLLMRewriteProvider::from_resolved(
        preset,
        cfg,
        Some("sk-local-test".to_string()),
        true,
        vec![],
        std::time::Duration::from_secs(5),
    );
    let r1 = rewriter
        .rewrite("嗯你好", SceneMode::General, &["GitHub".to_string()], "notepad.exe")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(r1.text, "整理完成");
    assert!(r1.thinking_detected);
    assert!(r1.thinking_patch_dropped);
    assert!(should_drop_temperature(&endpoint, "deepseek-flash"));
    assert_eq!(reqs.lock().unwrap().len(), 3);

    // Second call skips both thinking patch and temperature immediately (only 1 request).
    let r2 = rewriter
        .rewrite("嗯你好", SceneMode::General, &[], "notepad.exe")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(r2.text, "整理完成");
    assert!(r2.thinking_patch_dropped);
    assert_eq!(reqs.lock().unwrap().len(), 4);

    // 1b. Temperature-only 400 drops temperature first without caching thinking-patch drop.
    let (temp_url, temp_reqs) = spawn_mock_server(|req| {
        let body: serde_json::Value = serde_json::from_slice(&req.body).unwrap_or(serde_json::Value::Null);
        if body.get("temperature").is_some() {
            MockResponse::json(400, json!({"error": "unsupported temperature parameter"}))
        } else {
            MockResponse::json(
                200,
                json!({"choices": [{"finish_reason": "stop", "message": {"content": "只去温度"}}]}),
            )
        }
    })
    .await;
    let temp_ep = format!("{temp_url}/v1/chat/completions");
    let ds_preset = RewritePresetCatalog::shared().preset("deepseek").clone();
    let mut temp_cfg = ds_preset.default_config();
    temp_cfg.endpoint = temp_ep.clone();
    let temp_rw = OpenAICompatibleLLMRewriteProvider::from_resolved(
        ds_preset,
        temp_cfg,
        Some("k".to_string()),
        true,
        vec![],
        std::time::Duration::from_secs(5),
    );
    let tr = temp_rw
        .rewrite("你好", SceneMode::General, &[], "notepad.exe")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(tr.text, "只去温度");
    assert!(!tr.thinking_patch_dropped);
    assert!(should_drop_temperature(&temp_ep, "deepseek-flash"));
    assert!(!should_drop_thinking_patch(&temp_ep, "deepseek-flash"));
    assert_eq!(temp_reqs.lock().unwrap().len(), 2);

    // 1c. 400 mentioning `temperature` AFTER byte 180 still drops temperature first (P2-3),
    // and unclosed `<think>` after Unicode characters whose lowercase changes UTF-8 length never panics.
    let (cleaned_i, stripped_i) = clean_model_output("İstanbul \u{212A} <THINK>unclosed");
    assert!(stripped_i);
    assert_eq!(cleaned_i, "İstanbul \u{212A}");
    let deepseek = RewritePresetCatalog::shared().preset("deepseek");
    let long_temp_reqs = Arc::new(Mutex::new(Vec::<serde_json::Value>::new()));
    let long_temp_c = Arc::clone(&long_temp_reqs);
    let (long_url, _) = spawn_mock_server(move |req| {
        let body: serde_json::Value = serde_json::from_slice(&req.body).unwrap_or(json!({}));
        long_temp_c.lock().unwrap().push(body.clone());
        if body.get("temperature").is_some() {
            let pad = "x".repeat(220);
            MockResponse::json(400, json!({"error": format!("{pad} unsupported temperature")}))
        } else {
            MockResponse::json(200, json!({"choices": [{"finish_reason": "stop", "message": {"content": "去温度长响应"}}]}))
        }
    })
    .await;
    let long_ep = format!("{long_url}/v1/chat/completions");
    let mut lcfg = deepseek.default_config();
    lcfg.endpoint = long_ep.clone();
    let lrw = OpenAICompatibleLLMRewriteProvider::from_resolved(
        deepseek.clone(),
        lcfg.clone(),
        Some("k".to_string()),
        true,
        vec![],
        std::time::Duration::from_secs(3),
    );
    let lr = lrw.rewrite("你好", SceneMode::General, &[], "app").await.unwrap().unwrap();
    assert_eq!(lr.text, "去温度长响应");
    assert!(!lr.thinking_patch_dropped);
    assert!(should_drop_temperature(&long_ep, "deepseek-flash"));
    assert!(!should_drop_thinking_patch(&long_ep, "deepseek-flash"));
    let test_out = lrw.test_connection().await;
    assert!(test_out.ok);
    assert_eq!(test_out.model, "deepseek-flash");
    assert!(test_out.quality_note.is_none());

    let old: AppSettings = serde_json::from_str(r#"{"rewriteStrictGuard":true}"#).unwrap();
    let strict_lrw = OpenAICompatibleLLMRewriteProvider::from_resolved(
        deepseek.clone(),
        lcfg,
        Some("k".to_string()),
        true,
        vec![],
        std::time::Duration::from_secs(3),
    )
    .with_settings(old);
    let strict_test_out = strict_lrw.test_connection().await;
    assert!(strict_test_out.ok);
    assert!(strict_test_out.quality_note.is_none());

    // 2. Truncated (finish_reason = length), 401, 404.
    let (err_url, _) = spawn_mock_server(|req| match req.target.as_str() {
        "/trunc" => MockResponse::json(200, json!({"choices": [{"finish_reason": "length", "message": {"content": "半截"}}]})),
        "/401" => MockResponse::json(401, json!({"error": "bad key"})),
        "/404" => MockResponse::json(404, json!({"error": "missing model"})),
        "/405" => MockResponse::text(405, "Method Not Allowed"),
        "/api/tags" => MockResponse::json(200, json!({"models": [{"name": "qwen3:8b"}, {"name": "qwen3:4b"}]})),
        _ => MockResponse::text(404, "nope"),
    })
    .await;
    let custom = RewritePresetCatalog::shared().custom_preset().clone();
    for (path, expected) in [
        ("/trunc", RewriteError::Truncated),
        ("/401", RewriteError::Unauthorized),
        ("/404", RewriteError::ModelNotFound("m".to_string())),
        ("/405", RewriteError::EndpointNotFound(format!("{err_url}/405"))),
        ("/elsewhere", RewriteError::EndpointNotFound(format!("{err_url}/elsewhere"))),
    ] {
        let mut c = custom.default_config();
        c.endpoint = format!("{err_url}{path}");
        c.model = "m".to_string();
        let rw = OpenAICompatibleLLMRewriteProvider::from_resolved(
            custom.clone(),
            c,
            Some("k".to_string()),
            true,
            vec![],
            std::time::Duration::from_secs(3),
        );
        assert_eq!(rw.rewrite("a", SceneMode::General, &[], "app").await.unwrap_err(), expected);
    }

    // 3. Ollama local probe lists sorted installed models.
    let ollama = RewritePresetCatalog::shared().preset("ollama");
    let probe = OpenAICompatibleLLMRewriteProvider::probe_local_models(
        ollama,
        Some(&format!("{err_url}/v1/chat/completions")),
    )
    .await;
    assert!(probe.reachable);
    assert_eq!(probe.models, vec!["qwen3:4b", "qwen3:8b"]);

    // 4. Pipeline threshold, ASR key reuse, cached rebuild.
    let dir = TempDir::new("ai-polish-pipe");
    let store = Arc::new(Mutex::new(LexiconStore::open(Some(dir.path().to_path_buf()), true)));
    {
        let mut g = store.lock().unwrap();
        g.settings.select_rewrite_preset("aliyunQwen");
        let mut qcfg = g.settings.rewrite_config(Some("aliyunQwen"));
        qcfg.reuse_asr_key = true;
        g.settings.set_rewrite_config(qcfg, Some("aliyunQwen"));
        g.settings.ai_polish_enabled = true;
        g.settings.rewrite_min_chars = 60;
    }
    let keychain = Arc::new(InMemorySecretStore::new());
    keychain.set(ASREngineMode::AliyunQwen, false, "sk-qwen-asr").unwrap();
    let pipeline = DictationPipeline::new(Arc::clone(&store), Some(keychain));
    let creds = pipeline.resolve_llm_credentials(Some("aliyunQwen"), None, false);
    assert_eq!(creds.api_key.as_deref(), Some("sk-qwen-asr"));
    assert!(pipeline.is_rewrite_configured(Some("aliyunQwen"), None));
    assert_eq!(store.lock().unwrap().settings.rewrite_trigger_mode, RewriteTriggerMode::Always);
    assert!(pipeline.should_auto_polish("好的", SceneMode::General, "wechat.exe"));
    store.lock().unwrap().settings.rewrite_trigger_mode = RewriteTriggerMode::Chars;
    assert!(!pipeline.should_auto_polish(&"你".repeat(30), SceneMode::General, "wechat.exe"));
    assert!(pipeline.should_auto_polish(&"你".repeat(65), SceneMode::General, "wechat.exe"));
    assert!(!pipeline.should_auto_polish(&"你".repeat(1600), SceneMode::General, "wechat.exe"));
    assert!(!pipeline.should_auto_polish(&"你".repeat(65), SceneMode::Coding, "code.exe"));
    assert!(!pipeline.should_auto_polish(&"你".repeat(65), SceneMode::General, "1password.exe"));

    let base = pipeline
        .build_rule_session(
            ProcessTextRequest::new("嗯，我们明天下午三点开会讨论一下。"),
            RuleSessionOptions {
                external_polished_text: Some("我们明天下午 3 点开会讨论。".to_string()),
                rewrite_engine_label: Some("通义千问".to_string()),
                llm_latency_ms: Some(420),
                ..Default::default()
            },
        )
        .await;
    let rebuilt = pipeline.rebuild_session(&base, SceneMode::Chat).await;
    assert_eq!(rebuilt.id, base.id);
    assert_eq!(rebuilt.cached_llm_polish.as_deref(), Some("我们明天下午 3 点开会讨论。"));
    assert_eq!(rebuilt.llm_latency_ms, Some(420));

    // Rejected polish is skipped when rebuilding for a new scene.
    let mut rejected_base = base.clone();
    rejected_base.polish_rejected = true;
    let rebuilt_rej = pipeline.rebuild_session(&rejected_base, SceneMode::Notes).await;
    assert!(rebuilt_rej.polish_rejected);
    assert!(rebuilt_rej.cached_llm_polish.is_none());
    assert_ne!(rebuilt_rej.primary_style, CandidateStyle::AiPolished);

    // Duration trigger mode honors audio_duration_ms with 12-char silence floor and ~4 chars/s fallback.
    {
        let mut g = store.lock().unwrap();
        g.settings.rewrite_trigger_mode = RewriteTriggerMode::Duration;
        g.settings.rewrite_min_duration_seconds = 10;
    }
    assert!(pipeline.should_auto_polish_with_duration(&"你".repeat(15), SceneMode::General, "wechat.exe", 10_500));
    assert!(!pipeline.should_auto_polish_with_duration("好的", SceneMode::General, "wechat.exe", 12_000));
    assert!(!pipeline.should_auto_polish_with_duration(&"你".repeat(30), SceneMode::General, "wechat.exe", 5_000));
    assert!(pipeline.should_auto_polish_with_duration(&"你".repeat(45), SceneMode::General, "wechat.exe", 0));

    // Always trigger mode polishes short utterances (≥1 effective char) while still guarding empty, >1500 chars, coding, and private apps.
    {
        let mut g = store.lock().unwrap();
        g.settings.rewrite_trigger_mode = RewriteTriggerMode::Always;
    }
    assert!(pipeline.should_auto_polish_with_duration("好的", SceneMode::General, "wechat.exe", 600));
    assert!(pipeline.should_auto_polish_with_duration("嗯，今天下雨吗", SceneMode::Chat, "wechat.exe", 0));
    assert!(!pipeline.should_auto_polish_with_duration("", SceneMode::General, "wechat.exe", 1_000));
    assert!(!pipeline.should_auto_polish_with_duration("。。！？", SceneMode::General, "wechat.exe", 1_000));
    assert!(!pipeline.should_auto_polish_with_duration(&"你".repeat(1600), SceneMode::General, "wechat.exe", 0));
    assert!(!pipeline.should_auto_polish_with_duration("好的", SceneMode::Coding, "code.exe", 0));
    assert!(!pipeline.should_auto_polish_with_duration("好的", SceneMode::General, "1password.exe", 0));
    let always_json = serde_json::to_string(&store.lock().unwrap().settings).unwrap();
    assert!(always_json.contains("\"rewriteTriggerMode\":\"always\""));
    let roundtripped: AppSettings = serde_json::from_str(&always_json).unwrap();
    assert_eq!(roundtripped.rewrite_trigger_mode, RewriteTriggerMode::Always);

    // End-to-end short-sentence polish through mock loopback LLM under RewriteTriggerMode::Always.
    let (short_llm_url, short_llm_reqs) = spawn_mock_server(|_| {
        MockResponse::json(
            200,
            json!({
                "choices": [{
                    "message": {"content": "今天下雨吗？"},
                    "finish_reason": "stop"
                }]
            }),
        )
    })
    .await;
    {
        let mut g = store.lock().unwrap();
        g.settings.rewrite_preset_id = "custom_openai".to_string();
        g.settings.set_rewrite_config(
            RewriteProviderConfig {
                legacy_endpoint: None,
                endpoint: format!("{short_llm_url}/v1/chat/completions"),
                model: "mock-fast".to_string(),
                credential_mode: CredentialStorageMode::Environment,
                api_key_env_var: String::new(),
                reuse_asr_key: false,
                extra_body_json: String::new(),
                disable_thinking: true,
            },
            Some("custom_openai"),
        );
        g.settings.ai_polish_enabled = true;
        g.settings.rewrite_trigger_mode = RewriteTriggerMode::Chars;
        g.settings.rewrite_min_chars = 60;
        g.settings.sync_legacy_rewrite_fields(None);
    }
    let short_skipped = pipeline
        .process_text(ProcessTextRequest::new("嗯，那个，今天下雨吗"))
        .await;
    assert_eq!(short_llm_reqs.lock().unwrap().len(), 0);
    assert_ne!(short_skipped.primary_style, CandidateStyle::AiPolished);

    {
        let mut g = store.lock().unwrap();
        g.settings.rewrite_trigger_mode = RewriteTriggerMode::Always;
    }
    let short_polished = pipeline
        .process_text(ProcessTextRequest::new("嗯，那个，今天下雨吗"))
        .await;
    assert_eq!(short_llm_reqs.lock().unwrap().len(), 1);
    assert_eq!(short_polished.primary_style, CandidateStyle::AiPolished);
    assert_eq!(short_polished.edited_text, "今天下雨吗？");

    // 5. Doubao enable_ddc serialized when opted in.
    let (ddc_url, ddc_reqs) = spawn_mock_server(|_| {
        MockResponse::json(200, json!({"result": {"text": "你好"}}))
            .with_header("X-Api-Status-Code", "20000000")
    })
    .await;
    let wav = dir.path().join("ddc.wav");
    fs::write(&wav, make_pcm16_wav(16_000, 1, &[0u8; 64])).unwrap();
    let ddc_client = VolcengineDoubaoASRClient::new(
        "https://openspeech.bytedance.com/api/v3/auc/bigmodel/recognize/flash",
        "volc.bigasr.auc_turbo",
        VolcengineAuthMode::ApiKey,
        true,
        "zh",
        ResolvedCloudCredentials::new(Some("tok".to_string()), None, None, None, "test", ""),
        true,
        10.0,
    )
    .with_enable_ddc(true)
    .with_test_origin(&ddc_url);
    let _ = ddc_client.transcribe(&wav, &[], None).await.unwrap();
    let sent: serde_json::Value = serde_json::from_slice(&ddc_reqs.lock().unwrap()[0].body).unwrap();
    assert_eq!(sent["request"]["enable_ddc"], json!(true));
}

#[test]
fn test_v071_intensity_custom_instruction_punctuation_and_split_english() {
    // 1. Prompt tiers + split-English rule + custom instruction
    let light_msgs = build_rewrite_messages_with_options("测试", SceneMode::General, &[], RewriteIntensity::Light, "");
    let natural_msgs = build_rewrite_messages_with_options("测试", SceneMode::General, &[], RewriteIntensity::Natural, "语气随和");
    let concise_msgs = build_rewrite_messages_with_options("测试", SceneMode::General, &[], RewriteIntensity::Concise, "");
    assert!(light_msgs[0]["content"].as_str().unwrap().contains("轻度保真模式"));
    assert!(light_msgs[0]["content"].as_str().unwrap().contains("anti gravity → Antigravity"));
    assert!(natural_msgs[0]["content"].as_str().unwrap().contains("自然润色模式"));
    assert!(natural_msgs.as_array().unwrap().last().unwrap()["content"].as_str().unwrap().contains("用户补充整理要求：语气随和"));
    assert!(concise_msgs[0]["content"].as_str().unwrap().contains("精炼总结模式"));
    assert!(concise_msgs.as_array().unwrap().len() > natural_msgs.as_array().unwrap().len());

    // 2. Concise quality tier allows heavy distillation while still blocking hallucinated negations/numbers
    let rambling = "那个我刚才想了半天啊，昨天试了两次，前天又试了三次，感觉上面那排按钮太多了显得有点挤，总之我觉得还是左右分栏看着最顺眼，顺便把标点留空也加上吧。";
    let distilled = "改为左右分栏，顺便加上标点留空。";
    assert!(ChineseFormatter::llm_rewrite_quality_note_with_intensity(rambling, distilled, RewriteIntensity::Light).is_some());
    assert!(ChineseFormatter::llm_rewrite_quality_note_with_intensity(rambling, distilled, RewriteIntensity::Concise).is_none());
    assert!(ChineseFormatter::llm_rewrite_quality_note_with_intensity(rambling, "不要改为左右分栏。", RewriteIntensity::Concise).is_some());
    assert!(ChineseFormatter::llm_rewrite_quality_note_with_intensity(rambling, "改为左右分栏，预算 50 万。", RewriteIntensity::Concise).is_some());

    // 3. Default lexicon merges anti gravity / deep seek while protecting model names, domains & coding packages (P1-5)
    let entries = LexiconStore::default_entries();
    let formatted = ChineseFormatter::format(
        "我在用 anti gravity 和 deep seek 写代码。",
        SceneMode::General,
        &AppSettings::default(),
        &entries,
        None,
    );
    assert!(formatted.primary_text.contains("Antigravity"));
    assert!(formatted.primary_text.contains("DeepSeek"));

    let safe_boundary = ChineseFormatter::format(
        "deepseek-chat 和 openai.com 以及性能 vs code 质量。",
        SceneMode::General,
        &AppSettings::default(),
        &entries,
        None,
    );
    assert!(safe_boundary.primary_text.contains("deepseek-chat"));
    assert!(safe_boundary.primary_text.contains("openai.com"));
    assert!(safe_boundary.primary_text.contains("vs code"));

    let safe_coding = ChineseFormatter::format(
        "pip install openai",
        SceneMode::Coding,
        &AppSettings::default(),
        &entries,
        None,
    );
    assert_eq!(safe_coding.primary_text, "pip install openai");

    // Round-2 P1-3: Sentence-ending period still allows ASCII alias replacement while protecting domains
    let sentence_period = ChineseFormatter::format(
        "I love type less. I am using deep seek.",
        SceneMode::General,
        &AppSettings::default(),
        &entries,
        None,
    );
    assert_eq!(sentence_period.primary_text, "I love Typeless. I am using DeepSeek.");

    // Round-2 P2-4: prepare_for_llm_for_scene in coding mode keeps ASCII case-only aliases untouched
    let (prep_coding, _) = ChineseFormatter::prepare_for_llm_for_scene(
        "pip install openai",
        &entries,
        &AppSettings::default(),
        SceneMode::Coding,
        10,
    );
    assert_eq!(prep_coding, "pip install openai");

    // 4. Punctuation styles protect decimals, versions, clock/score ratios, URLs, quotes, lists, titles, fn args & indent (P1-4)
    let sample = "v0.7.1 测完了，4:30 开会，预算 1,000 元，延迟 0.78 秒！详见 https://example.com/a,b，你方便吗？";
    assert_eq!(
        ChineseFormatter::apply_punctuation_style(sample, PunctuationStyle::Spaced),
        "v0.7.1 测完了 4:30 开会 预算 1,000 元 延迟 0.78 秒！详见 https://example.com/a,b 你方便吗？"
    );
    assert_eq!(
        ChineseFormatter::apply_punctuation_style(sample, PunctuationStyle::Minimal),
        "v0.7.1 测完了 4:30 开会 预算 1,000 元 延迟 0.78 秒 详见 https://example.com/a,b 你方便吗"
    );
    assert_eq!(
        ChineseFormatter::apply_punctuation_style("他说“我到了。”然后走了", PunctuationStyle::Spaced),
        "他说“我到了”然后走了"
    );
    assert_eq!(
        ChineseFormatter::apply_punctuation_style("1、核心功能；\n2、上线时间。", PunctuationStyle::Spaced),
        "1、核心功能\n2、上线时间"
    );
    assert_eq!(
        ChineseFormatter::apply_punctuation_style("一、核心功能；\n  - 子项。", PunctuationStyle::Spaced),
        "一、核心功能\n  - 子项"
    );
    assert_eq!(
        ChineseFormatter::apply_punctuation_style(
            "我看了《你好，李焕英》，调用 foo(a, b)，比分是 3：1，时间 14：30。",
            PunctuationStyle::Minimal
        ),
        "我看了《你好，李焕英》 调用 foo(a, b) 比分是 3：1 时间 14：30"
    );
    assert_eq!(
        ChineseFormatter::apply_punctuation_style("1. 核心功能；\n2. 上线时间。", PunctuationStyle::Spaced),
        "1. 核心功能\n2. 上线时间"
    );

    // 5. Tone style prompt guidance, chat-only scope, coding protection, independent undo & JSON round-trip
    let poetic_msgs = build_rewrite_messages_full("今晚月色不错", SceneMode::Chat, &[], RewriteIntensity::Natural, RewriteToneStyle::Poetic, "");
    assert!(poetic_msgs.as_array().unwrap().last().unwrap()["content"].as_str().unwrap().contains("诗情画意"));

    let mut s = AppSettings::default();
    s.rewrite_intensity = RewriteIntensity::Concise;
    s.rewrite_tone_style = RewriteToneStyle::Poetic;
    s.rewrite_custom_instruction = "偏要点列表".to_string();
    s.punctuation_style = PunctuationStyle::Spaced;
    s.punctuation_chat_only = true;
    assert_eq!(s.effective_punctuation_style(SceneMode::Chat), PunctuationStyle::Spaced);
    assert_eq!(s.effective_punctuation_style(SceneMode::General), PunctuationStyle::Standard);
    assert_eq!(s.effective_punctuation_style(SceneMode::Coding), PunctuationStyle::Standard);

    let json_text = serde_json::to_string(&s).unwrap();
    let decoded: AppSettings = serde_json::from_str(&json_text).unwrap();
    assert_eq!(decoded.rewrite_intensity, RewriteIntensity::Concise);
    assert_eq!(decoded.rewrite_tone_style, RewriteToneStyle::Poetic);
    assert_eq!(decoded.rewrite_custom_instruction, "偏要点列表");
    assert_eq!(decoded.punctuation_style, PunctuationStyle::Spaced);
    assert!(decoded.punctuation_chat_only);

    s.punctuation_chat_only = false;
    let enum_out = ChineseFormatter::format("第一，看功能。第二，看时间。", SceneMode::General, &s, &[], None);
    assert_eq!(enum_out.primary_style, CandidateStyle::Bulleted);
    assert_eq!(enum_out.primary_text, "1. 看功能\n2. 看时间");

    let ai_out = ChineseFormatter::format(
        "那个，我刚看了一下，好像没问题，你方便直接发吗？",
        SceneMode::General,
        &s,
        &[],
        Some("我刚看了一下，没问题，你方便直接发吗？"),
    );
    assert_eq!(ai_out.primary_style, CandidateStyle::AiPolished);
    assert_eq!(ai_out.primary_text, "我刚看了一下 没问题 你方便直接发吗？");
    assert_eq!(
        ChineseFormatter::recompute_text(
            "那个，我刚看了一下，好像没问题，你方便直接发吗？",
            &ai_out.edits,
            &s,
            SceneMode::General
        ),
        ai_out.primary_text
    );
    let mut undone_punct = ai_out.edits.clone();
    for e in &mut undone_punct {
        if e.kind == EditKind::TonePolish {
            e.applied = false;
        }
    }
    assert_eq!(
        ChineseFormatter::recompute_text(
            "那个，我刚看了一下，好像没问题，你方便直接发吗？",
            &undone_punct,
            &s,
            SceneMode::General
        ),
        "我刚看了一下，没问题，你方便直接发吗？"
    );

    // A substantial rewrite also uses the chosen punctuation style.
    let manual_out = ChineseFormatter::format(
        "下午三点开会",
        SceneMode::General,
        &s,
        &[],
        Some("下午四点开会，记得准时参加。"),
    );
    assert_eq!(manual_out.primary_style, CandidateStyle::AiPolished);
    assert_eq!(manual_out.primary_text, "下午四点开会 记得准时参加");
    assert_eq!(
        ChineseFormatter::recompute_text("下午三点开会", &manual_out.edits, &s, SceneMode::General),
        "下午四点开会 记得准时参加"
    );
}

#[test]
fn history_context_learning_roundtrip() {
    use crate::history::Correction;
    let dir = TempDir::new("learn");
    let mut store = LexiconStore::open(Some(dir.path().to_path_buf()), true);
    let before = "请用 HY 做时机测试。";
    let after = "请用 AGY 做实机测试。";
    let id = Uuid::new_v4();
    store.append_history(HistoryRecord {
        id, revised_text: None, timestamp: Utc::now(), active_app_name: "Test".to_owned(),
        scene: SceneMode::General, raw_text: "请用 AGY 做时机测试。".to_owned(),
        final_text: before.to_owned(), selected_style: CandidateStyle::AiPolished,
        asr_engine_label: "stub".to_owned(), engine_location: EngineLocation::Local,
        asr_latency_ms: 1, applied_replacements: vec![], applied_edits: vec![],
    });
    let pairs = Correction::suggestions(before, after);
    assert_eq!(pairs.iter().map(|p| p.from.as_str()).collect::<Vec<_>>(), ["HY","时机测试"]);
    assert_eq!(store.revise_history(id,after,&pairs),Some(2));
    let loaded=LexiconStore::open(Some(dir.path().to_path_buf()),false);
    assert_eq!(loaded.history[0].display_text(),after);
    assert_eq!(loaded.history[0].final_text,before);
    let next = "等待时机。明天做时机测试。HY WHY HYDRA https://example.com/HY";
    for ai in [None,Some(next)] {
        let result=ChineseFormatter::format(next,SceneMode::General,&loaded.settings,&loaded.entries,ai);
        assert_eq!(result.primary_text,"等待时机。明天做实机测试。AGY WHY HYDRA https://example.com/HY");
    }
    assert_eq!(Correction::suggestions("请做时机测试一下","请做时际测试一下")[0].from, "时机测试");
    assert_eq!(Correction::suggestions("国际机测试","机器机测试")[0].from, "国际机测试");
    assert!(Correction::suggestions("机","际").is_empty());
    assert!(Correction::suggestions("句子！","句子。").is_empty());
}

#[test]
fn old_strict_setting_cannot_veto_a_usable_rewrite() {
    let cfg: AppSettings = serde_json::from_str(
        r#"{"rewriteStrictGuard":true,"aiPolishEnabled":true,"rewriteDirectTimeoutSeconds":3.5}"#,
    ).unwrap();
    assert!(cfg.ai_polish_enabled);
    assert_eq!(cfg.rewrite_direct_timeout_seconds, 3.5);
    assert!(serde_json::to_value(&cfg).unwrap().get("rewriteStrictGuard").is_none());
    for (old,new) in [
        ("不要删除草稿，也不要发送邮件。","不要删除草稿，也发送邮件。"),
        ("给小林 200 元，给小王 300 元。","给小林 300 元，给小王 200 元。"),
        ("Please do not send the document.","Please send the document."),
        ("本番には送信しないでください。","本番には送信してください。")
    ] {
        let result = ChineseFormatter::format(old, SceneMode::General, &cfg, &[], Some(new));
        assert_eq!(result.primary_style, CandidateStyle::AiPolished);
        assert_eq!(result.primary_text, new);
        assert!(result.candidates.iter().any(|c| c.text == old));
        assert!(!result.edits.iter().any(|e| e.kind == EditKind::LlmRewrite && e.protection_note.is_some()));
    }
}

#[test]
fn stale_credentials_disabled_terms_and_conflicting_aliases_are_ignored() {
    let mut cfg = AppSettings::default();
    let mut provider = cfg.rewrite_config(Some("custom"));
    provider.endpoint = "https://example.invalid/first".into();
    cfg.set_rewrite_config(provider.clone(), Some("custom"));
    let first = cfg.rewrite_config(Some("custom")).account("custom");
    provider.endpoint = "https://other.invalid/second".into();
    cfg.set_rewrite_config(provider.clone(), Some("custom"));
    let second = cfg.rewrite_config(Some("custom")).account("custom");
    assert_ne!(first, second);
    provider.endpoint = "https://other.invalid/second?key=fixture".into();
    cfg.set_rewrite_config(provider, Some("custom"));
    assert!(!serde_json::to_string(&cfg).unwrap().contains("fixture"));
    let mut item = LexiconEntry::new("晴宇");
    item.aliases = vec!["轻羽".into()];
    item.enabled = false;
    let (text, hints) = ChineseFormatter::prepare_for_llm("发给轻羽", &[item], &cfg, 10);
    assert_eq!(text, "发给轻羽");
    assert!(hints.is_empty());
    let mut entries = Vec::new();
    let pair = &crate::history::Correction::suggestions("HY", "AGY")[0];
    assert!(!pair.appears_in_transcript("WHY HYDRA https://example.com/HY"));
    assert!(pair.appears_in_transcript("请打开 hy"));
    assert!(pair.teach(&mut entries));
    assert!(!pair.teach(&mut entries));
    assert!(!crate::history::Correction::suggestions("HY", "XYZ")[0].teach(&mut entries));
    assert_eq!(entries.len(), 1);
}

#[test]
fn shared_revision_pairs() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../eval/history_learning_cases.json");
    let cases: Vec<[String; 4]> = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    for [old, new, from, to] in cases {
        let pairs = history::Correction::suggestions(&old, &new);
        let expected = if from.is_empty() { vec![] } else { vec![history::Correction { from, to }] };
        assert_eq!(pairs, expected, "{old}");
    }
}

#[test]
fn spelling_relearns_saved_revision_and_raw_variants() {
    let dir = TempDir::new("spellings");
    let mut store = LexiconStore::open(Some(dir.path().to_path_buf()), true);
    let draft = "我在 LinuxDo 讨论。";
    let id = Uuid::new_v4();
    let rec = HistoryRecord {
        id, revised_text: Some(draft.into()), timestamp: Utc::now(), active_app_name: "Test".into(),
        scene: SceneMode::Chat, raw_text: "我在 Linux 度讨论。".into(),
        final_text: "我在 Linux.do 讨论。".into(), selected_style: CandidateStyle::AiPolished,
        asr_engine_label: "stub".into(), engine_location: EngineLocation::Local,
        asr_latency_ms: 1, applied_replacements: vec![], applied_edits: vec![],
    };
    store.append_history(rec.clone());
    let pairs = history::Correction::review(&rec, draft, &store.entries);
    assert_eq!(pairs.iter().map(|p| p.from.as_str()).collect::<Vec<_>>(), ["Linux.do","Linux 度"]);
    assert_eq!(store.revise_history(id, draft, &pairs), Some(2));
    let copy = LexiconStore::open(Some(dir.path().to_path_buf()), false);
    assert!(history::Correction::review(&rec, draft, &copy.entries).is_empty());
    assert_eq!(copy.entries.iter().filter(|e| e.term == "LinuxDo").count(), 1);
    for input in ["Linux度","Linux 度","Linux Do","Linux.do","linuxdo"] {
        let raw = format!("请打开 {input}，在 Linux 系统上测试。");
        let result = ChineseFormatter::format(&raw, SceneMode::General, &copy.settings, &copy.entries, None);
        assert_eq!(result.primary_text,"请打开 LinuxDo，在 Linux 系统上测试。");
    }
    let raw = "Linux 系统。https://linux.do/help 和 me@linux.do";
    let result = ChineseFormatter::format(raw, SceneMode::General, &copy.settings, &copy.entries, None);
    assert_eq!(result.primary_text, raw);
}

#[test]
fn spelling_restores_only_present_words_and_undo() {
    let cfg = AppSettings::default();
    let mut word = LexiconEntry::new("LinuxDo");
    word.aliases = vec!["Linux Do".into()];
    let mut entries = vec![word];
    assert!(history::Correction::suggestions("HY", "AGY")[0].teach(&mut entries));
    let raw = "我想打开 Linux Do。";
    let ai = "打开 Linux.do 和 HY。";
    let out = ChineseFormatter::format(raw, SceneMode::General, &cfg, &entries, Some(ai));
    assert_eq!(out.primary_text, "打开 LinuxDo 和 HY。");
    let mut edits = out.edits;
    let i = edits.iter().position(|e| e.kind == EditKind::TermRestoration).unwrap();
    let render = |items: &[TextEditItem]| ChineseFormatter::recompute_text(raw, items, &cfg, SceneMode::General);
    assert_eq!(render(&edits), out.primary_text);
    edits[i].applied = false;
    assert_eq!(render(&edits), ai);
    edits[i].applied = true;
    edits.iter_mut().find(|e| e.kind == EditKind::LlmRewrite).unwrap().applied = false;
    assert_eq!(render(&edits), "我想打开 LinuxDo。");
    assert_eq!(ChineseFormatter::format(raw, SceneMode::General, &cfg, &entries, Some("打开新方案。")).primary_text, "打开新方案。");
}

#[test]
fn spelling_remote_prompt_contains_only_visible_terms() {
    let mut word = LexiconEntry::new("LinuxDo");
    word.aliases = vec!["Linux Do".into()];
    let entries = [word, LexiconEntry::new("晴宇"), LexiconEntry::new("私人专名")];
    let raw = "请把 Linux Do 发给清雨";
    let cfg = AppSettings::default();
    let (local, hints) = ChineseFormatter::prepare_for_llm(raw, &entries, &cfg, 10);
    let (cloud, visible) = ChineseFormatter::prepare_for_destination(raw, &entries, &cfg, SceneMode::General, 10, false);
    assert_eq!(local, cloud);
    assert!(hints.contains(&"晴宇".into()));
    assert_eq!(visible, ["LinuxDo"]);
    let terms = rewrite::visible_terms(&cloud, &["Linux".into(),"LinuxDo".into(),"晴宇".into(),"私人专名".into()]);
    assert_eq!(terms,["LinuxDo"]);
    let body = build_rewrite_messages(&cloud, SceneMode::General, &terms);
    assert!(body.as_array().unwrap().last().unwrap()["content"].as_str().unwrap().contains("优先保留以下专有名词拼写：LinuxDo。"));
}

#[test]
fn spelling_case_and_competing_outputs() {
    let mut entries = Vec::new();
    for (from, to) in [("Linux Do","Linuxdo"), ("Linux 度","LinuxDo"), ("HY","AGY")] {
        let pair = history::Correction { from: from.into(), to: to.into() };
        assert!(pair.teach(&mut entries));
    }
    assert_eq!(entries.len(), 2);
    assert!(history::Correction::suggestions("时机测试","实机测试")[0].teach(&mut entries));
    let run = |raw: &str, reply: Option<&str>| {
        ChineseFormatter::format(raw, SceneMode::General, &AppSettings::default(), &entries, reply).primary_text
    };
    assert_eq!(run("等待时机测试新版，再做时机测试。", None), "等待时机测试新版，再做实机测试。");
    assert_eq!(run("打开 Linux 度量工具和 Linux 度。", None), "打开 Linux 度量工具和 LinuxDo。");
    assert_eq!(run("What can Linux do for me?", None), "What can Linux do for me?");
    assert_eq!(run("Linux Do 和 Linux度。", None),"LinuxDo 和 LinuxDo。");
    assert_eq!(run("打开 HY。", Some("现在打开 A G Y。")),"现在打开 AGY。");
    assert_eq!(run("打开 HY。", Some("使用 AGY 或 HY。")),"使用 AGY 或 HY。");
    assert_eq!(run("打开 HY。", Some("使用 HY 或 HY。")),"使用 HY 或 HY。");
}

#[test]
fn test_multilingual_prompt_and_output() {
    let input = "请说 Of course, it can. 明日はどうですか？";
    for scene in SceneMode::ALL {
        for intensity in RewriteIntensity::ALL {
            for tone in RewriteToneStyle::ALL {
                let msgs = build_rewrite_messages_full(input, scene, &[], intensity, tone, "");
                let list = msgs.as_array().unwrap();
                let system = list[0]["content"].as_str().unwrap();
                let user = list.last().unwrap()["content"].as_str().unwrap();
                assert!(system.contains("保持原语种，不要翻译"));
                assert!(!system.contains("中文书面语") && !user.contains("中文书面语"));
                assert!(user.ends_with(&format!("<transcript>{input}</transcript>")));
                for sample in ["Can you send me the link?", "明日3時にGitHubで確認します。"] {
                    assert!(list.iter().any(|msg| msg["role"] == "assistant" && msg["content"] == sample));
                }
            }
        }
    }

    let cases: Vec<serde_json::Value> = serde_json::from_str(include_str!(
        "../../../../eval/dictation_language_cases.json"
    )).unwrap();
    for item in cases {
        let raw = item["input"].as_str().unwrap();
        let output = item["output"].as_str().unwrap();
        let use_ai = item["useAI"].as_bool().unwrap();
        let mut settings = AppSettings::default();
        settings.rewrite_custom_instruction = item["instruction"].as_str().unwrap_or("").into();
        let result = ChineseFormatter::format(raw, SceneMode::General, &settings, &[], Some(output));
        assert_eq!(result.primary_style == CandidateStyle::AiPolished, use_ai, "{raw}");
        if !use_ai {
            let local = ChineseFormatter::format(raw, SceneMode::General, &settings, &[], None);
            assert_eq!(result.primary_text, local.primary_text, "{raw}");
            assert!(result.candidates.iter().any(|c| c.style == CandidateStyle::AiPolished && c.text == output), "{raw}");
        }
    }
}

#[test]
fn test_japanese_spacing_and_english_sentence_endings() {
    assert_eq!(
        ChineseFormatter::apply_cjk_spacing("明日の午後3時に会議です。用GitHub提交"),
        "明日の午後3時に会議です。用 GitHub 提交"
    );
    let format = |raw| ChineseFormatter::format(raw, SceneMode::General, &AppSettings::default(), &[], None);
    assert!(format("Hello world.").candidates.iter().all(|c| !c.text.contains(".。")));
    assert!(format("Hello world").candidates.iter().any(|c| c.text == "Hello world."));
}

fn deepgram(model: &str, language: &str) -> DeepgramASRClient {
    let creds = ResolvedCloudCredentials::new(Some("k".into()), None, None, None, "test", "");
    DeepgramASRClient::new(ASREngineMode::Deepgram.default_config().endpoint, model, language, true, creds, true, 10.0)
        .preferring_simplified(true)
}

#[test]
fn deepgram_hints_simplified_chinese_only_for_mixed_nova_3() {
    let hints = |c: DeepgramASRClient| -> Vec<String> {
        c.resolved_url(None).unwrap().query_pairs().filter(|(k, _)| k == "language_hint").map(|(_, v)| v.into_owned()).collect()
    };
    assert_eq!(hints(deepgram("nova-3", "multi")), ["zh-CN", "en"]);
    assert_eq!(hints(deepgram("", "")), ["zh-CN", "en"], "the defaults");
    assert!(hints(deepgram("nova-3", "multi").preferring_simplified(false)).is_empty());
    // The service ignores or refuses hints here, and a language the user picked stands as it is.
    for (model, language) in [("nova-3", "zh-TW"), ("nova-3", "ja"), ("nova-2", "multi"), ("nova-3-medical", "multi")] {
        assert!(hints(deepgram(model, language)).is_empty(), "{model} {language}");
    }
}

#[test]
fn simplified_chinese_gives_way_to_a_traditional_system() {
    use crate::i18n::traditional_first;
    for tags in [&["zh-Hans-CN", "en-US"][..], &["zh-CN"], &["en-US"], &["en-US", "zh-Hans-HK", "zh-Hant-TW"], &[]] {
        assert!(!traditional_first(tags), "{tags:?}");
    }
    for tags in [&["zh-Hant-TW", "en-US"][..], &["zh-TW"], &["en-US", "zh-HK"], &["zh_MO"]] {
        assert!(traditional_first(tags), "{tags:?}");
    }
}

#[tokio::test]
async fn deepgram_retries_without_a_refused_hint() {
    let dir = TempDir::new("dg-hint");
    let wav = dir.path().join("a.wav");
    fs::write(&wav, make_pcm16_wav(16_000, 1, &[1u8, 2, 3, 4])).unwrap();
    for (status, requests) in [(400, 2), (401, 1)] {
        let (url, seen) = spawn_mock_server(move |r| {
            if r.target.contains("language_hint") {
                MockResponse::json(status, json!({"err_code": "INVALID_QUERY_PARAMETER"}))
            } else {
                MockResponse::json(200, json!({"results": {"channels": [{"alternatives": [{"transcript": "照常识别"}]}]}}))
            }
        })
        .await;
        let result = deepgram("nova-3", "multi").with_test_origin(&url).transcribe(&wav, &[], None).await;
        match status {
            400 => assert_eq!(result.unwrap().text, "照常识别"),
            _ => assert!(matches!(result, Err(ASRError::ServerError(401, _)))),
        }
        assert_eq!(seen.lock().unwrap().len(), requests);
    }
}

#[test]
fn every_function_key_can_be_a_shortcut() {
    for (key, name) in [(112, "F1"), (131, "F20"), (132, "F21"), (133, "F22"), (134, "F23"), (135, "F24")] {
        let key = CustomHotkey { key, modifiers: 0, hold: false };
        assert!(key.is_valid(), "{name}");
        assert_eq!(key.title(), name);
        let mut settings = AppSettings { custom_hotkey: Some(key), ..Default::default() };
        settings.hotkey_mode = HotkeyTriggerMode::Toggle;
        let reread: AppSettings = serde_json::from_value(serde_json::to_value(&settings).unwrap()).unwrap();
        assert_eq!(reread.custom_hotkey, Some(key), "{name} survives a restart");
    }
    assert!(!CustomHotkey { key: 136, modifiers: 0, hold: false }.is_valid());
}

#[test]
fn test_cloud_automatic_and_explicit_languages() {
    for mode in ASREngineMode::ALL {
        let expected = match mode {
            ASREngineMode::LocalQwenHTTP => continue,
            ASREngineMode::GoogleCloudSTT => "cmn-Hans-CN",
            ASREngineMode::Deepgram => "multi",
            _ => "",
        };
        let mut cfg = mode.default_config();
        assert_eq!(cfg.language, expected);
        for lang in ["zh", "en", "ja"] {
            cfg.language = lang.into();
            let data = serde_json::to_string(&cfg).unwrap();
            assert_eq!(serde_json::from_str::<CloudASRConfig>(&data).unwrap().language, lang);
        }
    }
}

#[test]
fn one_unreadable_row_does_not_hide_the_rest_or_block_saving() {
    let dir = TempDir::new("bad-row");
    let mut store = LexiconStore::open(Some(dir.path().to_path_buf()), false);
    for term in ["甲", "乙"] {
        store.upsert_entry(LexiconEntry::with_options(
            Uuid::new_v4(), term, LexiconCategory::Tech, vec![], 1, None, false, false, "",
        ));
    }
    let file = dir.path().join("lexicon.json");
    let mut rows: Vec<serde_json::Value> = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    let kept = rows.len();
    rows[0]["category"] = json!("addedInAFutureVersion");
    rows.push(json!({"term": 42}));
    let damaged = serde_json::to_vec(&rows).unwrap();
    fs::write(&file, &damaged).unwrap();

    let mut store = LexiconStore::open(Some(dir.path().to_path_buf()), false);
    assert_eq!(store.entries.len(), kept, "only the broken row is skipped");
    assert!(store.entries.iter().any(|e| e.category == LexiconCategory::Custom));
    assert!(store.persistence_failures > 0);
    assert!(store.last_persistence_error.as_ref().is_some_and(|e| e.contains("lexicon.backup-1.json")));
    assert_eq!(fs::read(dir.path().join("lexicon.backup-1.json")).unwrap(), damaged);
    store.upsert_entry(LexiconEntry::with_options(
        Uuid::new_v4(), "丙", LexiconCategory::Tech, vec![], 1, None, false, false, "",
    ));
    assert_eq!(LexiconStore::open(Some(dir.path().to_path_buf()), false).entries.len(), kept + 1);

    // A file cut off between the two renames of a save comes back.
    fs::rename(&file, dir.path().join("lexicon.json.bak")).unwrap();
    assert_eq!(LexiconStore::open(Some(dir.path().to_path_buf()), false).entries.len(), kept + 1);
}

#[test]
fn settings_from_a_mac_still_protect_windows_password_managers() {
    let load = |value: serde_json::Value| serde_json::from_value::<AppSettings>(value).unwrap();
    let from_mac = load(json!({"privateAppBundleIDs": ["com.apple.Terminal"], "privateAppDefaultsVersion": 1}));
    assert!(from_mac.is_private_app("KeePassXC.exe") && from_mac.is_private_app("com.apple.Terminal"));
    let mut emptied = from_mac.clone();
    emptied.private_app_bundle_ids.clear();
    let emptied = load(serde_json::to_value(&emptied).unwrap());
    assert!(emptied.private_app_bundle_ids.is_empty(), "a list emptied on purpose stays empty");
    assert_eq!(emptied.private_app_defaults_version, 1, "the Mac value is passed through");
}

#[test]
fn terminal_process_list_is_configurable_and_defaults_include_emacs() {
    assert_eq!(normalize_terminal_process_entry("emacs-29.4").as_deref(), Some("emacs-29.4.exe"));
    assert_eq!(normalize_terminal_process_entry(r#" "C:\Tools\Extra" "#).as_deref(), Some("Extra.exe"));
    assert_eq!(normalize_terminal_process_entry("EMACS.EXE").as_deref(), Some("EMACS.EXE"));
    assert_eq!(normalize_terminal_process_entry("   "), None);

    let mut settings = AppSettings::default();
    assert!(settings.is_terminal_process("runemacs.exe"));
    assert!(settings.is_terminal_process("EMACS.EXE"));
    assert!(!settings.is_terminal_process("https://example.com/cmd.exe"));
    assert!(!settings.is_terminal_process("foo\\emacs.exe"));
    settings.terminal_process_names.push("myterm.exe".into());
    settings.terminal_process_names.push("emacs-29.4".into());
    let json = serde_json::to_value(&settings).unwrap();
    assert!(json.get("terminalProcessNames").is_some());
    let decoded: AppSettings = serde_json::from_value(json).unwrap();
    assert!(decoded.is_terminal_process("MyTerm.exe"));
    assert!(decoded.is_terminal_process("emacs-29.4.exe"));
    assert!(decoded.is_terminal_process("emacs.exe"));
    let emptied: AppSettings = serde_json::from_value(json!({"terminalProcessNames": []})).unwrap();
    assert!(emptied.terminal_process_names.is_empty());
    assert!(!emptied.is_terminal_process("emacs.exe"));
    let legacy: AppSettings = serde_json::from_value(json!({})).unwrap();
    assert!(legacy.is_terminal_process("runemacs.exe"));
}

#[test]
fn chosen_homophones_are_learned_unless_turned_off_since() {
    let load = |value: serde_json::Value| serde_json::from_value::<AppSettings>(value).unwrap();
    assert!(AppSettings::default().learn_chosen_homophones);
    // Every file from before had it as off, because that was the default.
    let mut settings = load(json!({"autoLearnCorrections": false}));
    assert!(settings.learn_chosen_homophones);
    settings.learn_chosen_homophones = false;
    assert!(!load(serde_json::to_value(&settings).unwrap()).learn_chosen_homophones);
}

#[test]
fn keys_pasted_into_an_address_are_not_stored_or_sent() {
    let mut settings = AppSettings::default();
    let before = settings.cloud_config(ASREngineMode::OpenAICompatibleCloud);
    for endpoint in ["https://asr.example.com/v1?key=sk-secret", "https://sk-secret@asr.example.com/v1", "https://asr.example.com/v1#sk"] {
        let mut config = before.clone();
        config.endpoint = endpoint.into();
        settings.set_cloud_config(ASREngineMode::OpenAICompatibleCloud, config);
        assert_eq!(settings.cloud_config(ASREngineMode::OpenAICompatibleCloud).endpoint, before.endpoint);
    }
    // The speech key is only reused on a host that already receives it.
    settings.select_rewrite_preset("aliyunQwen");
    let mut config = settings.rewrite_config(Some("aliyunQwen"));
    config.reuse_asr_key = true;
    assert!(settings.can_reuse_speech_key(Some("aliyunQwen"), Some(&config)));
    config.endpoint = "https://other.example.com/v1/chat/completions".into();
    assert!(!settings.can_reuse_speech_key(Some("aliyunQwen"), Some(&config)));
}

#[test]
fn early_connections_only_go_to_services_already_allowed() {
    let dir = TempDir::new("preconnect");
    let store = Arc::new(Mutex::new(LexiconStore::open(Some(dir.path().to_path_buf()), false)));
    let keychain = Arc::new(InMemorySecretStore::new());
    let pipeline = DictationPipeline::new(Arc::clone(&store), Some(Arc::clone(&keychain) as Arc<dyn SecretStore>));
    let set = |change: &dyn Fn(&mut AppSettings)| change(&mut store.lock().unwrap().settings);
    assert_eq!(pipeline.online_endpoints("notepad.exe", false), (None, None), "on-device by default");
    set(&|s| { s.asr_mode = ASREngineMode::OpenAI; s.ai_polish_enabled = false; });
    assert_eq!(pipeline.online_endpoints("notepad.exe", false), (None, None), "no key and no consent");
    keychain.set(ASREngineMode::OpenAI, false, "sk-test").unwrap();
    assert_eq!(pipeline.online_endpoints("notepad.exe", false), (None, None), "no consent");
    set(&|s| s.set_upload_consent(ASREngineMode::OpenAI, true));
    let (speech, polish) = pipeline.online_endpoints("notepad.exe", false);
    assert!(speech.is_some_and(|e| e.starts_with("https://api.openai.com/")) && polish.is_none());
    assert_eq!(pipeline.online_endpoints("1password.exe", false), (None, None), "private apps never go online");

    let origin = |endpoint: &str| crate::pipeline::online_origin(endpoint).map(|u| u.to_string());
    assert_eq!(origin("https://api.example.com/v1/audio?x=1").as_deref(), Some("https://api.example.com/"));
    assert_eq!(origin("http://127.0.0.1:11434/v1"), None);
    assert_eq!(origin("http://api.example.com/v1"), None, "plain HTTP is not allowed");
    assert_eq!(origin(""), None);
}

#[tokio::test]
async fn local_service_replies_that_are_not_speech_are_not_typed() {
    let dir = TempDir::new("reply-type");
    let wav = dir.path().join("a.wav");
    fs::write(&wav, make_pcm16_wav(16_000, 1, &[1u8; 3200])).unwrap();
    for (reply, expected) in [
        (MockResponse::json(200, json!({"text": " 你好 "})), Some("你好")),
        (MockResponse::json(200, json!({"error": "busy"})), None),
        (MockResponse { headers: vec![("Content-Type".into(), "text/html; charset=utf-8".into())], ..MockResponse::text(200, "<html>登录</html>") }, None),
        (MockResponse::text(200, "{\"这是\": 口述的文字}"), Some("{\"这是\": 口述的文字}")),
    ] {
        let (url, _) = spawn_mock_server(move |_| reply.clone()).await;
        let result = LocalQwenASRClient::new(&url, 5.0, false).transcribe(&wav, &[], None).await;
        assert_eq!(result.ok().map(|r| r.text).as_deref(), expected);
    }
}

#[test]
fn cleanup_keeps_what_was_said() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../eval/text_cleanup_cases.json");
    let file: serde_json::Value = serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
    let cases = file["cases"].as_array().unwrap();
    assert!(cases.len() > 20);
    let entries = LexiconStore::default_entries();
    for item in cases {
        let scene: SceneMode = serde_json::from_value(item["scene"].clone()).unwrap();
        let input = item["input"].as_str().unwrap();
        let result = ChineseFormatter::format(input, scene, &AppSettings::default(), &entries, None);
        assert_eq!(result.primary_text, item["expected"].as_str().unwrap());
    }

    let mut entry = LexiconEntry::new("王磊");
    entry.category = LexiconCategory::PeopleBrand;
    entry.aliases = vec!["王蕾".into()];
    let format = |entry: &LexiconEntry, text: &str| {
        let entries = std::slice::from_ref(entry);
        ChineseFormatter::format(text, SceneMode::General, &AppSettings::default(), entries, None).primary_text
    };
    assert_eq!(format(&entry, "发给王蕾"), "发给王蕾", "a name nobody corrected may be another person");
    entry.history_aliases = vec!["王蕾".into()];
    assert_eq!(format(&entry, "发给王蕾"), "发给王磊");

    assert!(ChineseFormatter::language_review_note("好的。", "OK.", "").is_some());
    assert!(ChineseFormatter::language_review_note("好的。", "好。", "").is_none());
}

/// The regex engine gives up on such input. Ignoring that error used to loop forever.
#[test]
fn polish_survives_long_runs_of_digits() {
    let text = "1234567890".repeat(120);
    let settings = AppSettings::default();
    let polished = format!("{text}吧");
    assert_eq!(ChineseFormatter::format(&text, SceneMode::General, &settings, &[], Some(&polished)).primary_style, CandidateStyle::AiPolished);
}

#[test]
fn conflicts_keep_their_order_and_count_an_alias_once() {
    let entry = |term: &str, aliases: &[&str]| {
        let mut e = LexiconEntry::new(term);
        e.aliases = aliases.iter().map(|a| a.to_string()).collect();
        e
    };
    let dir = TempDir::new("conflicts");
    let mut store = LexiconStore::open(Some(dir.path().to_path_buf()), false);
    store.entries = (0..12).map(|i| entry(&format!("词{i}"), &[&format!("别{}", i / 2)])).collect();
    let first: Vec<String> = store.all_conflicts().into_iter().map(|c| c.message).collect();
    assert_eq!(first.len(), 6);
    for _ in 0..10 {
        assert!(store.all_conflicts().into_iter().map(|c| c.message).eq(first.iter().cloned()));
    }
    store.entries = vec![entry("GitHub", &["git hub"])];
    assert_eq!(store.detect_conflicts(&entry("Gitee", &["git hub", "Git Hub", "gitee"]), None).len(), 1);
}

// MARK: - Feature shortcuts

#[test]
fn translation_requests_and_checks_match_the_shared_cases() {
    // Shared with the Mac tests, so both apps send the same request and judge results alike.
    let cases: serde_json::Value = serde_json::from_str(include_str!("../../../../eval/translation_cases.json")).unwrap();
    let from = |v: &serde_json::Value| v.clone();
    for item in cases["prompts"].as_array().unwrap() {
        let settings = AppSettings {
            // Ordinary polish settings must not leak in. The extra instruction asks for the opposite here.
            rewrite_intensity: RewriteIntensity::Concise,
            rewrite_tone_style: RewriteToneStyle::Cold,
            rewrite_custom_instruction: "不要翻译".into(),
            ..Default::default()
        };
        let mut rewriter = OpenAICompatibleLLMRewriteProvider::new(settings);
        rewriter.config.model = "test".into();
        rewriter.translation = Some(serde_json::from_value(from(&item["language"])).unwrap());
        rewriter.translation_tone = serde_json::from_value(from(&item["tone"])).unwrap();
        let terms: Vec<String> = serde_json::from_value(from(&item["terms"])).unwrap();
        let scene: SceneMode = serde_json::from_value(from(&item["scene"])).unwrap();
        let (body, _) = rewriter.build_request_body(item["text"].as_str().unwrap(), scene, &terms, false).unwrap();
        assert_eq!(body["messages"], item["messages"], "{} {}", item["language"], item["tone"]);
    }
    for item in cases["checks"].as_array().unwrap() {
        let language = serde_json::from_value(from(&item["language"])).unwrap();
        let text = item["text"].as_str().unwrap();
        assert_eq!(ChineseFormatter::translation_review_note(text, language).is_none(), item["accepted"].as_bool().unwrap(), "{text}");
    }
}

#[test]
fn every_language_can_be_written_in_every_tone() {
    // The names below follow the interface language, the request never does.
    let _guard = I18N_LOCK.write().unwrap();
    let before = current_interface_language();
    set_interface_language(InterfaceLanguage::ZhHans);
    for action in DictationAction::all().filter(|a| a.language().is_some() && a.tone().is_some()) {
        let messages = action.language().unwrap().messages("明天三点开会", SceneMode::Chat, &[], &[], action.tone());
        assert_eq!(messages.as_array().unwrap().len(), 6, "{action:?}");
        let text = messages.as_array().unwrap().iter().map(|m| m["content"].as_str().unwrap()).collect::<String>();
        assert!(text.contains(&action.tone().unwrap().title()) && text.contains("明天三点开会") && !text.contains('{'), "{action:?}");
    }
    set_interface_language(before);
}

#[test]
fn translation_is_used_where_ordinary_polish_would_hold_it_back() {
    let settings = AppSettings {
        punctuation_style: PunctuationStyle::Minimal,
        ..Default::default()
    };
    let raw = "嗯，明天下午三点半开会，不要迟到。";
    let result = "We're meeting at 3:30 p.m. tomorrow, so don't be late.";
    let format = |text, action| ChineseFormatter::format_for_action(raw, SceneMode::Chat, &settings, &[], Some(text), action);
    assert_ne!(format(result, None).primary_style, CandidateStyle::AiPolished);
    let english = Some(DictationAction::Translate(TranslationLanguage::English));
    let done = format(result, english);
    assert_eq!(done.primary_text, result, "Chinese chat punctuation must not strip an English sentence");
    assert!(done.corrections.is_empty());
    let styles: Vec<_> = done.candidates.iter().map(|c| c.style).collect();
    assert_eq!(styles, [CandidateStyle::AiPolished, CandidateStyle::Polished, CandidateStyle::Raw]);
    assert_eq!(ChineseFormatter::recompute_for_action(raw, &done.edits, &settings, SceneMode::Chat, english), result);

    let warm = Some(DictationAction::TranslateInStyle(TranslationLanguage::English, RewriteToneStyle::Warm));
    assert_eq!(format(result, warm).primary_text, result, "judged as a translation, whatever the tone");
    assert_ne!(format("明天下午三点半开会哦，别迟到呀。", warm).primary_style, CandidateStyle::AiPolished);

    let untranslated = format("明天下午三点半开会，别迟到。", english);
    assert_ne!(untranslated.primary_style, CandidateStyle::AiPolished);
    assert!(untranslated.candidates.iter().any(|c| c.style == CandidateStyle::AiPolished), "still offered for the user to check");

    // Already spoken in the requested language, so the reply repeats it.
    let same = "See you on Monday.";
    let out = ChineseFormatter::format_for_action(same, SceneMode::General, &AppSettings::default(), &[], Some(same), english);
    assert_eq!(out.primary_style, CandidateStyle::AiPolished);

    let mut entry = LexiconEntry::new("清语");
    entry.aliases = vec!["Qingyu".into()];
    let out = ChineseFormatter::format_for_action("清语今天更新了", SceneMode::General, &AppSettings::default(), &[entry],
                                                  Some("Qingyu was updated today."), english);
    assert_eq!(out.primary_text, "Qingyu was updated today.");
}

#[test]
fn a_style_shortcut_uses_its_own_style_and_the_ordinary_rules() {
    let settings = AppSettings {
        punctuation_style: PunctuationStyle::Spaced,
        ..Default::default()
    };
    let raw = "明天下午三点开会，记得带资料，别迟到了。";
    // Both ordinary polish and the style shortcut accept large changes.
    let warm = "明天下午三点我们开会哦，记得提前带上需要用的资料，路上慢些走，注意时间别迟到啦。";
    let style = Some(DictationAction::Style(RewriteToneStyle::Warm));
    let format = |text, action| ChineseFormatter::format_for_action(raw, SceneMode::Chat, &settings, &[], Some(text), action);
    assert_eq!(format(warm, None).primary_style, CandidateStyle::AiPolished);
    let done = format(warm, style);
    assert_eq!(done.primary_style, CandidateStyle::AiPolished);
    assert!(!done.primary_text.contains('，'), "the chosen punctuation still applies");
    assert_eq!(format("明天下午五点开会。", style).primary_style, CandidateStyle::AiPolished);
    let plain = ChineseFormatter::format_for_action("你好。", SceneMode::General, &AppSettings::default(), &[], Some("你好。"), style);
    assert_eq!(plain.primary_style, CandidateStyle::AiPolished, "nothing needed changing");
}

#[test]
fn feature_shortcuts_round_trip_and_never_share_a_key() {
    let mut s: AppSettings = serde_json::from_str("{}").unwrap();
    assert_eq!(s.dictation_shortcuts, DictationShortcut::STANDARD);
    assert!(s.active_dictation_shortcuts().is_empty(), "no key is taken until the user records one");
    assert_eq!(DictationAction::all().count(), 39);

    let translate = DictationAction::Translate;
    let (english, japanese, korean) = (translate(TranslationLanguage::English), translate(TranslationLanguage::Japanese), translate(TranslationLanguage::Korean));
    let (warm, cold) = (DictationAction::Style(RewriteToneStyle::Warm), DictationAction::Style(RewriteToneStyle::Cold));
    let key = |key, hold| CustomHotkey { key, modifiers: 2, hold };
    s.set_hotkey_for(english, Some(key(49, false)));
    s.set_hotkey_for(warm, Some(key(50, true)));
    s.set_hotkey_for(korean, Some(key(51, false)));
    assert_eq!(s.added_shortcuts().iter().map(|x| x.action).collect::<Vec<_>>(), [korean]);
    let mut s: AppSettings = serde_json::from_value(serde_json::to_value(&s).unwrap()).unwrap();
    assert_eq!(s.active_dictation_shortcuts(), [(english, key(49, false)), (warm, key(50, true)), (korean, key(51, false))]);
    assert!(s.shortcut_problem(key(49, false), cold).is_some(), "one key does one thing");
    assert!(s.shortcut_problem(key(49, false), english).is_none(), "saving the same key again is fine");
    assert!(s.shortcut_problem(CustomHotkey::ESCAPE, english).is_some());

    s.change_shortcut(english, japanese);
    assert_eq!(s.main_shortcuts()[1], DictationShortcut { action: japanese, hotkey: Some(key(49, false)) });
    s.change_shortcut(japanese, korean);
    s.change_shortcut(japanese, cold);
    assert_eq!((s.hotkey_for(korean), s.hotkey_for(cold)), (Some(key(51, false)), None));
    s.remove_shortcut(korean);
    s.remove_shortcut(japanese);
    let both = DictationAction::TranslateInStyle(TranslationLanguage::English, RewriteToneStyle::Warm);
    assert_eq!(s.dictation_shortcuts.iter().map(|x| (x.action, x.hotkey.is_some())).collect::<Vec<_>>(), [(japanese, false), (warm, true), (both, false)],
               "the first row of each kind stays and only loses its key");

    s.set_hotkey_for(japanese, Some(key(32, false)));
    assert_eq!(s.active_dictation_shortcuts().len(), 1, "Alt+Space already starts dictation");
    s.set_hotkey_preset(HotkeyPreset::RightOptionHold);
    assert_eq!(s.active_dictation_shortcuts().len(), 2, "Alt+Space can be pressed while Right Alt is held to talk");
    s.cancel_hotkey = Some(key(32, false));
    assert_eq!(s.active_dictation_shortcuts().len(), 1);
}

#[test]
fn ordinary_dictation_takes_a_language_and_a_tone_separately() {
    use DictationAction::{Translate, TranslateInStyle};
    use RewriteToneStyle::Warm;
    use TranslationLanguage::Japanese;
    let mut s = AppSettings::default();
    assert_eq!(s.everyday_action(), None);
    s.dictation_translation = Some(Japanese);
    s.rewrite_tone_style = Warm;
    assert_eq!(s.everyday_action(), Some(Translate(Japanese)), "the tone belongs to AI polish, which is off");
    assert_eq!(s.everyday_tone(), RewriteToneStyle::None);
    s.ai_polish_enabled = true;
    assert_eq!(s.everyday_action(), Some(TranslateInStyle(Japanese, Warm)));
    let saved = serde_json::to_value(&s).unwrap();
    assert_eq!(saved["dictationTranslation"], "japanese", "as on the Mac");
    assert_eq!(serde_json::from_value::<AppSettings>(saved).unwrap().everyday_action(), s.everyday_action());
    s.rewrite_tone_style = RewriteToneStyle::None;
    assert_eq!(s.everyday_action(), Some(Translate(Japanese)));
    s.dictation_translation = None;
    s.rewrite_tone_style = Warm;
    assert_eq!((s.everyday_action(), s.everyday_tone()), (None, Warm), "AI polish handles a tone by itself");
    for old in ["{}", r#"{"dictationTranslation":"klingon"}"#] {
        assert_eq!(serde_json::from_str::<AppSettings>(old).unwrap().dictation_translation, None);
    }
}

#[test]
fn one_key_for_a_translation_in_a_style() {
    use DictationAction::{Style, Translate, TranslateInStyle};
    use RewriteToneStyle::{Cold, Strict, Warm};
    use TranslationLanguage::{English, Japanese, Korean};
    let mut s = AppSettings::default();
    let key = Some(CustomHotkey { key: 163, modifiers: 0, hold: true });
    s.set_hotkey_for(TranslateInStyle(English, Warm), key);
    s.change_shortcut(TranslateInStyle(English, Warm), TranslateInStyle(Japanese, Warm));
    s.change_shortcut(TranslateInStyle(Japanese, Warm), TranslateInStyle(Japanese, Strict));
    let changed = TranslateInStyle(Japanese, Strict);
    assert_eq!(s.hotkey_for(changed), key, "language and style change on their own");
    s.change_shortcut(changed, Translate(Korean));
    let actions = |s: &AppSettings| s.main_shortcuts().iter().map(|x| x.action).collect::<Vec<_>>();
    assert_eq!(actions(&s), [Style(Warm), Translate(English), changed], "it stays a key that does both");
    assert_eq!(s.next_styled_translation(), Some(TranslateInStyle(English, Warm)));

    assert_eq!(serde_json::to_value(changed).unwrap(), serde_json::json!({ "translate": "japanese", "style": "strict" }));
    let s: AppSettings = serde_json::from_value(serde_json::to_value(&s).unwrap()).unwrap();
    assert_eq!(s.active_dictation_shortcuts(), [(changed, key.unwrap())]);
    // Saved by a version that had only the first two kinds.
    let old = r#"{"dictationShortcuts":[{"action":{"translate":"korean"}},{"action":{"style":"cold"}}]}"#;
    assert_eq!(actions(&serde_json::from_str(old).unwrap()), [Style(Cold), Translate(Korean), TranslateInStyle(English, Warm)]);
}

#[test]
fn feature_shortcuts_are_saved_as_on_the_mac_and_skip_unknown_ones() {
    let saved = r#"{"dictationShortcuts":[
      {"hotkey":{"key":49,"modifiers":2,"hold":false},"action":{"translate":"korean"}},
      {"hotkey":{"key":50,"modifiers":2,"hold":false},"action":{"translate":"klingon"}},
      {"hotkey":{"key":51,"modifiers":2,"hold":false},"action":{"summarize":"short"}},
      {"hotkey":{"key":52,"modifiers":2,"hold":false},"action":{"style":"none"}},
      {"hotkey":{"key":0,"modifiers":0,"hold":false},"action":{"style":"cold"}},
      {"action":{"style":"poetic"}},
      {"hotkey":{"key":53,"modifiers":2,"hold":false},"action":{"translate":"korean"}},
      "?",
      {"hotkey":{"key":54,"modifiers":2,"hold":true},"action":{"style":"strict"}}
    ]}"#;
    let list = serde_json::from_str::<AppSettings>(saved).unwrap().dictation_shortcuts;
    let expected = serde_json::json!([
        { "action": { "translate": "korean" }, "hotkey": { "key": 49, "modifiers": 2, "hold": false } },
        { "action": { "style": "cold" } },
        { "action": { "style": "strict" }, "hotkey": { "key": 54, "modifiers": 2, "hold": true } },
        { "action": { "translate": "english", "style": "warm" } },
    ]);
    assert_eq!(serde_json::to_value(&list).unwrap(), expected);
    let empty: AppSettings = serde_json::from_str(r#"{"dictationShortcuts":[]}"#).unwrap();
    assert_eq!(empty.dictation_shortcuts, DictationShortcut::STANDARD);
}

#[test]
fn a_feature_key_works_whatever_automatic_polish_is_set_to() {
    let dir = TempDir::new("translation");
    let store = Arc::new(Mutex::new(LexiconStore::open(Some(dir.path().to_path_buf()), false)));
    let pipeline = DictationPipeline::new(Arc::clone(&store), Some(Arc::new(InMemorySecretStore::new()) as Arc<dyn SecretStore>));
    store.lock().unwrap().settings.select_rewrite_preset("custom");
    assert!(!pipeline.should_run_action("好", "notepad.exe"), "no service configured");
    {
        let settings = &mut store.lock().unwrap().settings;
        let mut config = settings.rewrite_config(Some("custom"));
        config.endpoint = "http://127.0.0.1:9/v1/chat/completions".into();
        config.model = "test".into();
        settings.set_rewrite_config(config, Some("custom"));
        assert!(!settings.ai_polish_enabled);
    }
    assert!(pipeline.should_run_action("好", "notepad.exe"));
    assert!(pipeline.should_run_action(&"长".repeat(3000), "notepad.exe"));
    assert!(!pipeline.should_auto_polish("好", SceneMode::General, "notepad.exe"));
    assert!(!pipeline.should_run_action("好", "1password.exe"), "private apps never reach a language model");
    assert!(pipeline.online_endpoints("notepad.exe", false).1.is_none());
    assert!(pipeline.online_endpoints("notepad.exe", true).1.is_some());
    assert!(pipeline.online_endpoints("1password.exe", true).1.is_none());
    assert_eq!(DictationAction::timeout(&"长".repeat(9000)).as_secs(), 60);
    assert_eq!(DictationAction::timeout("好").as_secs(), 12);
}

#[test]
fn the_pearl_is_all_there_is_and_takes_the_nearest_of_its_colours() {
    use crate::{AppPalette, PearlColour, RecordingLook};
    let read = |v: serde_json::Value| serde_json::from_value::<AppSettings>(v).unwrap();

    let fresh = AppSettings::default();
    assert_eq!((fresh.palette, fresh.pearl, fresh.recording_look), (AppPalette::Pearl, PearlColour::Dawn, RecordingLook::Ball));
    assert!(!fresh.show_paste_notice && !read(json!({})).show_paste_notice);
    assert!(read(json!({ "showPasteNotice": true })).show_paste_notice);

    for (name, pearl) in [
        ("whiteOrange", PearlColour::Amber),
        ("whiteViolet", PearlColour::Violet),
        ("whiteBlue", PearlColour::Sea),
        ("monoWarmGray", PearlColour::Dawn),
        ("neon", PearlColour::Dawn),
    ] {
        let old = read(json!({ "palette": name }));
        assert_eq!((old.palette, old.pearl, old.recording_look), (AppPalette::Pearl, pearl, RecordingLook::Ball), "{name}");
        // Somebody who had tried the pearl before going back to it gets the one they had.
        assert_eq!(read(json!({ "palette": name, "pearl": "jade" })).pearl, PearlColour::Jade, "{name}");
    }
    let odd = read(json!({ "palette": "neon", "pearl": "coal", "recordingLook": 7 }));
    assert_eq!((odd.palette, odd.pearl, odd.recording_look), (AppPalette::Pearl, PearlColour::Dawn, RecordingLook::Ball));

    for pearl in PearlColour::ALL {
        for recording_look in RecordingLook::ALL {
            let kept = AppSettings { pearl, recording_look, show_paste_notice: true, ..AppSettings::default() };
            let back = read(serde_json::to_value(&kept).unwrap());
            assert_eq!((back.palette, back.pearl, back.recording_look, back.show_paste_notice), (AppPalette::Pearl, pearl, recording_look, true));
        }
    }
    // The names the Mac writes.
    let written = serde_json::to_value(AppSettings { pearl: PearlColour::Smoke, recording_look: RecordingLook::Bar, ..AppSettings::default() }).unwrap();
    assert_eq!((&written["palette"], &written["pearl"], &written["recordingLook"], &written["showPasteNotice"]), (&json!("pearl"), &json!("smoke"), &json!("bar"), &json!(false)));
}

#[test]
fn a_base_address_becomes_the_chat_address() {
    for (typed, sent) in [
        ("http://127.0.0.1:3425/v1", "http://127.0.0.1:3425/v1/chat/completions"),
        (" http://127.0.0.1:3425/v1/ ", "http://127.0.0.1:3425/v1/chat/completions"),
        ("http://localhost:3425", "http://localhost:3425/v1/chat/completions"),
        ("http://[::1]:3425/", "http://[::1]:3425/v1/chat/completions"),
        ("https://openrouter.ai/api/v1", "https://openrouter.ai/api/v1/chat/completions"),
        ("https://ark.cn-beijing.volces.com/api/v3", "https://ark.cn-beijing.volces.com/api/v3/chat/completions"),
        (
            "https://generativelanguage.googleapis.com/v1beta/openai/",
            "https://generativelanguage.googleapis.com/v1beta/openai/chat/completions",
        ),
        ("https://api.example.com/v1/chat/completions", "https://api.example.com/v1/chat/completions"),
        ("https://my.example.com/polish", "https://my.example.com/polish"),
        ("https://my.example.com/voice", "https://my.example.com/voice"),
        ("", ""),
        ("127.0.0.1:3425/v1", "127.0.0.1:3425/v1"),
    ] {
        assert_eq!(EngineEndpoint::chat_completions(typed), sent, "{typed}");
    }
    for preset in &RewritePresetCatalog::shared().presets {
        assert_eq!(EngineEndpoint::chat_completions(&preset.endpoint), preset.endpoint, "{}", preset.id);
    }
}

/// A relay on this computer: filled in up to /v1, and it asks for a key.
#[tokio::test]
async fn a_local_relay_gets_its_own_key_and_never_another_one() {
    let (url, requests) = spawn_mock_server(|req| match (req.target.as_str(), req.headers.get("authorization").map(String::as_str)) {
        ("/v1/chat/completions", Some("Bearer sk-relay")) => {
            MockResponse::json(200, json!({"choices": [{"message": {"content": "我们四点见。"}}]}))
        }
        ("/v1/chat/completions", _) => MockResponse::json(401, json!({"error": "missing key"})),
        _ => MockResponse::text(404, "404 page not found"),
    })
    .await;
    let dir = TempDir::new("local-relay");
    let store = Arc::new(Mutex::new(LexiconStore::open(Some(dir.path().to_path_buf()), true)));
    let keychain = Arc::new(InMemorySecretStore::new());
    let address = format!("{url}/v1");
    let set = |change: &dyn Fn(&mut RewriteProviderConfig)| {
        let settings = &mut store.lock().unwrap().settings;
        let mut cfg = settings.rewrite_config(Some("custom"));
        change(&mut cfg);
        settings.set_rewrite_config(cfg, Some("custom"));
    };
    store.lock().unwrap().settings.select_rewrite_preset("custom");
    // What an older build may have left behind: keys of online services under the plain name and in the environment.
    keychain.set_llm("custom", "sk-online").unwrap();
    set(&|c| (c.endpoint, c.model) = (address.clone(), "openai/gpt-6-luna".into()));
    let pipeline = DictationPipeline::new(Arc::clone(&store), Some(keychain.clone() as Arc<dyn SecretStore>));
    let send = || async {
        let writer = pipeline.make_openai_rewriter(None, None, std::time::Duration::from_secs(5));
        writer.rewrite("我们三点，不对，四点见", SceneMode::General, &[], "app").await
    };

    assert!(pipeline.is_rewrite_configured(None, None));
    assert!(matches!(send().await, Err(RewriteError::MissingAPIKey(_))));
    assert!(requests.lock().unwrap().iter().all(|r| !r.headers.contains_key("authorization")));

    let account = store.lock().unwrap().settings.rewrite_config(Some("custom")).account("custom");
    assert_eq!(account, format!("custom|{address}"));
    keychain.set_llm(&account, "sk-relay").unwrap();
    assert_eq!(send().await.unwrap().unwrap().text, "我们四点见。");

    // Another address on this computer does not get the key of this one.
    set(&|c| c.endpoint = format!("{url}/other/v1"));
    assert_eq!(pipeline.resolve_llm_credentials(None, None, false).api_key, None);

    // A variable that belongs to an online service stays out too; one of the user's own is read.
    set(&|c| (c.credential_mode, c.api_key_env_var) = (CredentialStorageMode::Environment, "OPENAI_API_KEY".into()));
    assert_eq!(store.lock().unwrap().settings.rewrite_config(Some("custom")).key_variable(), "");
    set(&|c| c.api_key_env_var = "PATH".into());
    assert_eq!(pipeline.resolve_llm_credentials(None, None, false).api_key, std::env::var("PATH").ok());
}
