use std::collections::VecDeque;
use std::time::Duration;

use chrono::{DateTime, Utc};
use reqwest::redirect::Policy;
use reqwest::{Method, RequestBuilder, Response};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use url::Url;

use crate::models::EngineEndpoint;
use crate::sync_keys::{from_base64_url, to_base64_url, KeyGrant, ShownKey, SyncCollection, SyncDevice, WebSignIn};

#[derive(Clone, Debug, PartialEq, Eq, Error)]
#[error("{status} {code}")]
pub struct CloudFailure {
    /// 0: no answer.
    pub status: u16,
    pub code: String,
}

impl CloudFailure {
    pub fn offline() -> Self {
        Self { status: 0, code: "offline".into() }
    }

    fn unknown(status: u16) -> Self {
        Self { status, code: "unknown".into() }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudMember {
    pub account_id: String,
    pub key_id: Option<String>,
    pub membership: CloudMembership,
    pub devices: Vec<CloudDevice>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloudMembership {
    pub active: bool,
    /// What is there can still be fetched, also for a while after the end.
    #[serde(default = "yes")]
    pub readable: bool,
    pub until: Option<DateTime<Utc>>,
    pub sources: Vec<CloudMembershipSource>,
}

fn yes() -> bool {
    true
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloudMembershipSource {
    pub source: String,
    pub until: DateTime<Utc>,
    pub renews: bool,
    pub active: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudDevice {
    pub id: String,
    pub name: String,
    pub platform: String,
    pub last_seen_at: DateTime<Utc>,
    pub is_this: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct RemoteRecord {
    pub collection: String,
    pub id: String,
    pub seq: i64,
    /// `None`: deleted.
    pub blob: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SyncChange {
    pub collection: SyncCollection,
    pub id: String,
    /// The version this device saw last. 0: none.
    pub base: i64,
    pub blob: Option<String>,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudLogin {
    pub account_id: String,
    pub device_id: String,
    pub device_token: String,
}

/// How far another device is with handing over the key.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyAnswer {
    pub answer: Option<String>,
    pub sealed: Option<String>,
    pub key_id: Option<String>,
    /// The name of the device that answered.
    pub by: Option<String>,
}

/// Another device of the owner that waits for the key.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WaitingDevice {
    pub device_id: String,
    pub name: String,
    pub platform: String,
    pub commitment: String,
    /// `no`, `here` or `elsewhere`.
    pub answered: String,
    pub public_key: Option<String>,
    pub number: Option<String>,
}

impl WaitingDevice {
    /// What it shows after it got the answer.
    pub fn shown(&self) -> Option<ShownKey> {
        let part = |text: &Option<String>| from_base64_url(text.as_deref()?)?.try_into().ok();
        Some(ShownKey { public_key: part(&self.public_key)?, number: part(&self.number)? })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloudNews {
    Changed,
    /// A device asks for the key, or got it.
    KeyRequest,
}

#[derive(Clone, Debug, Deserialize)]
pub struct SyncPage {
    pub reset: bool,
    pub records: Vec<RemoteRecord>,
    pub seq: i64,
    pub more: bool,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Pushed {
    pub seq: i64,
    pub results: Vec<PushResult>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct PushResult {
    pub id: String,
    pub seq: Option<i64>,
    pub conflict: Option<RemoteRecord>,
}

/// Talks to TaroVoice Cloud. Everything it sends about the owner's words is encrypted already.
#[derive(Clone)]
pub struct CloudClient {
    base: Url,
    quick: reqwest::Client,
    streams: reqwest::Client,
}

impl CloudClient {
    pub fn new(base: &str) -> Option<Self> {
        let base = Url::parse(base).ok()?;
        let builder = || {
            let builder = reqwest::Client::builder()
                .user_agent("TaroVoice")
                .connect_timeout(Duration::from_secs(20))
                .pool_idle_timeout(Duration::from_secs(60))
                .redirect(Policy::none());
            if EngineEndpoint::loopback(&base) { builder.no_proxy() } else { builder }
        };
        let quick = builder().timeout(Duration::from_secs(20)).build().ok()?;
        // The server sends a sign of life every 25 seconds.
        let streams = builder().read_timeout(Duration::from_secs(70)).build().ok()?;
        Some(Self { base, quick, streams })
    }

    fn request(&self, client: &reqwest::Client, method: Method, path: &str, token: Option<&str>) -> RequestBuilder {
        let request = client.request(method, self.base.join(path).expect("a path on the server"));
        match token {
            Some(token) => request.bearer_auth(token),
            None => request,
        }
    }

    async fn send(request: RequestBuilder) -> Result<Response, CloudFailure> {
        #[derive(Deserialize)]
        struct Refusal {
            error: String,
        }
        let response = request.send().await.map_err(|_| CloudFailure::offline())?;
        let status = response.status();
        if status.is_success() {
            return Ok(response);
        }
        // A page from somebody in between, such as a hotel's sign-in page, has no code.
        Err(match response.json::<Refusal>().await {
            Ok(refusal) => CloudFailure { status: status.as_u16(), code: refusal.error },
            Err(_) => CloudFailure::unknown(status.as_u16()),
        })
    }

    async fn read<T: DeserializeOwned>(response: Response) -> Result<T, CloudFailure> {
        let bytes = response.bytes().await.map_err(|_| CloudFailure::offline())?;
        serde_json::from_slice(&bytes).map_err(|_| CloudFailure::unknown(0))
    }

    // MARK: Signing in

    /// For the browser.
    pub fn sign_in_page(&self, web: &WebSignIn) -> String {
        web.page(&self.base).into()
    }

    pub async fn sign_in(&self, web: &WebSignIn, code: &str, device: &SyncDevice) -> Result<CloudLogin, CloudFailure> {
        let body = serde_json::json!({ "code": code, "verifier": web.verifier, "device": device });
        Self::read(Self::send(self.request(&self.quick, Method::POST, "/v1/session/web", None).json(&body)).await?).await
    }

    // MARK: Getting the key

    pub async fn request_key(&self, commitment: &[u8], token: &str) -> Result<(), CloudFailure> {
        let body = serde_json::json!({ "commitment": to_base64_url(commitment) });
        Self::send(self.request(&self.quick, Method::PUT, "/v1/key/request", Some(token)).json(&body)).await?;
        Ok(())
    }

    /// `None`: it took too long, or somebody ended it.
    pub async fn key_answer(&self, token: &str) -> Result<Option<KeyAnswer>, CloudFailure> {
        match Self::send(self.request(&self.quick, Method::GET, "/v1/key/request", Some(token))).await {
            Ok(answer) => Self::read(answer).await.map(Some),
            Err(failure) if failure.code == "no_request" => Ok(None),
            Err(failure) => Err(failure),
        }
    }

    pub async fn reveal(&self, shown: &ShownKey, token: &str) -> Result<(), CloudFailure> {
        let body = serde_json::json!({ "publicKey": to_base64_url(&shown.public_key), "number": to_base64_url(&shown.number) });
        Self::send(self.request(&self.quick, Method::PUT, "/v1/key/request/reveal", Some(token)).json(&body)).await?;
        Ok(())
    }

    pub async fn end_key_request(&self, token: &str) -> Result<(), CloudFailure> {
        Self::send(self.request(&self.quick, Method::DELETE, "/v1/key/request", Some(token))).await?;
        Ok(())
    }

    /// The key, locked with the recovery code.
    pub async fn recovery(&self, token: &str) -> Result<Vec<u8>, CloudFailure> {
        #[derive(Deserialize)]
        struct Recovery {
            recovery: String,
        }
        let found: Recovery = Self::read(Self::send(self.request(&self.quick, Method::GET, "/v1/key/recovery", Some(token))).await?).await?;
        from_base64_url(&found.recovery).ok_or_else(|| CloudFailure::unknown(0))
    }

    // MARK: Handing the key on, on a device that has it

    /// Who waits for the key.
    pub async fn waiting(&self, token: &str) -> Result<Vec<WaitingDevice>, CloudFailure> {
        #[derive(Deserialize)]
        struct Requests {
            requests: Vec<WaitingDevice>,
        }
        let found: Requests = Self::read(Self::send(self.request(&self.quick, Method::GET, "/v1/key/requests", Some(token))).await?).await?;
        Ok(found.requests)
    }

    pub async fn answer(&self, grant: &KeyGrant, device: &str, token: &str) -> Result<(), CloudFailure> {
        let body = serde_json::json!({ "answer": to_base64_url(&grant.answer), "commitment": to_base64_url(&grant.commitment) });
        Self::send(self.request(&self.quick, Method::POST, &format!("/v1/key/requests/{device}/answer"), Some(token)).json(&body)).await?;
        Ok(())
    }

    pub async fn approve(&self, sealed: &[u8], device: &str, token: &str) -> Result<(), CloudFailure> {
        let body = serde_json::json!({ "sealed": to_base64_url(sealed) });
        Self::send(self.request(&self.quick, Method::POST, &format!("/v1/key/requests/{device}/approve"), Some(token)).json(&body)).await?;
        Ok(())
    }

    /// The first device names the key. With the same key again: a new recovery code, and the old one is good for nothing.
    /// `wrapped`: the key, locked with the recovery code.
    pub async fn set_key(&self, key_id: &str, wrapped: &[u8], token: &str) -> Result<(), CloudFailure> {
        self.name_key(Method::PUT, "/v1/key", key_id, wrapped, token).await
    }

    /// All devices and the recovery code are gone. Everything on the server goes, and the other devices are signed out.
    pub async fn start_over(&self, key_id: &str, wrapped: &[u8], token: &str) -> Result<(), CloudFailure> {
        self.name_key(Method::POST, "/v1/key/reset", key_id, wrapped, token).await
    }

    async fn name_key(&self, method: Method, path: &str, key_id: &str, wrapped: &[u8], token: &str) -> Result<(), CloudFailure> {
        let body = serde_json::json!({ "keyId": key_id, "recovery": to_base64_url(wrapped) });
        Self::send(self.request(&self.quick, method, path, Some(token)).json(&body)).await?;
        Ok(())
    }

    // MARK: Signed in

    /// What the store signed. The server asks the store, not the one who brings it.
    pub async fn bring(&self, purchases: &[String], store: &str, token: &str) -> Result<CloudMembership, CloudFailure> {
        let body = serde_json::json!({ "store": store, "purchases": purchases });
        Self::read(Self::send(self.request(&self.quick, Method::POST, "/v1/membership/purchases", Some(token)).json(&body)).await?).await
    }

    pub async fn delete_account(&self, token: &str) -> Result<(), CloudFailure> {
        Self::send(self.request(&self.quick, Method::DELETE, "/v1/me", Some(token))).await?;
        Ok(())
    }

    pub async fn member(&self, token: &str) -> Result<CloudMember, CloudFailure> {
        Self::read(Self::send(self.request(&self.quick, Method::GET, "/v1/me", Some(token))).await?).await
    }

    pub async fn remove_device(&self, id: &str, token: &str) -> Result<(), CloudFailure> {
        Self::send(self.request(&self.quick, Method::DELETE, &format!("/v1/devices/{id}"), Some(token))).await?;
        Ok(())
    }

    /// `full`: this is a later page of everything there is.
    pub async fn pull(&self, since: i64, only: Option<SyncCollection>, full: bool, token: &str) -> Result<SyncPage, CloudFailure> {
        let full = if full { "&full=true" } else { "" };
        let only = only.map(|c| format!("&collection={}", c.as_str())).unwrap_or_default();
        let path = format!("/v1/sync?since={since}{full}{only}");
        Self::read(Self::send(self.request(&self.quick, Method::GET, &path, Some(token))).await?).await
    }

    pub async fn push(&self, changes: &[SyncChange], key_id: &str, token: &str) -> Result<Pushed, CloudFailure> {
        let body = serde_json::json!({ "keyId": key_id, "changes": changes });
        Self::read(Self::send(self.request(&self.quick, Method::POST, "/v1/sync", Some(token)).json(&body)).await?).await
    }

    /// Says when another device did something.
    pub async fn events(&self, token: &str) -> Result<CloudEvents, CloudFailure> {
        let response = Self::send(self.request(&self.streams, Method::GET, "/v1/events", Some(token))).await?;
        Ok(CloudEvents { response, line: Vec::new(), news: CloudNews::Changed, waiting: VecDeque::new() })
    }
}

pub struct CloudEvents {
    response: Response,
    line: Vec<u8>,
    news: CloudNews,
    waiting: VecDeque<CloudNews>,
}

impl CloudEvents {
    /// Waits for the next one. `None` when the connection ends.
    pub async fn next(&mut self) -> Option<CloudNews> {
        loop {
            if let Some(news) = self.waiting.pop_front() {
                return Some(news);
            }
            let chunk = self.response.chunk().await.ok()??;
            for byte in chunk {
                if byte != b'\n' {
                    self.line.push(byte);
                    continue;
                }
                if self.line.starts_with(b"event:") {
                    self.news = if self.line.ends_with(b"request") { CloudNews::KeyRequest } else { CloudNews::Changed };
                } else if self.line.starts_with(b"data:") && self.waiting.back() != Some(&self.news) {
                    self.waiting.push_back(self.news);
                }
                self.line.clear();
            }
        }
    }
}
