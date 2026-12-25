use std::time::Duration;

use chrono::{DateTime, Utc};
use reqwest::redirect::Policy;
use reqwest::{Method, RequestBuilder, Response};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use url::Url;

use crate::models::EngineEndpoint;
use crate::sync_keys::{PairingRequest, SyncCollection};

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

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudMember {
    pub account_id: String,
    pub key_id: Option<String>,
    pub membership: CloudMembership,
    pub devices: Vec<CloudDevice>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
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

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct CloudMembershipSource {
    pub source: String,
    pub until: DateTime<Utc>,
    pub renews: bool,
    pub active: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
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

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Pairing {
    pub id: String,
    pub poll_token: String,
    pub expires_at: DateTime<Utc>,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PairingClaim {
    pub account_id: String,
    pub device_id: String,
    pub device_token: String,
    pub sealed: String,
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

    pub async fn start_pairing(&self, request: &PairingRequest) -> Result<Pairing, CloudFailure> {
        Self::read(Self::send(self.request(&self.quick, Method::POST, "/v1/pairings", None).json(request)).await?).await
    }

    /// `None`: nobody agreed yet.
    pub async fn claim(&self, pairing: &Pairing) -> Result<Option<PairingClaim>, CloudFailure> {
        let path = format!("/v1/pairings/{}/claim", pairing.id);
        let answer = Self::send(self.request(&self.quick, Method::POST, &path, Some(&pairing.poll_token))).await?;
        if answer.status().as_u16() == 202 {
            return Ok(None);
        }
        Self::read(answer).await.map(Some)
    }

    // MARK: Signed in

    pub async fn member(&self, token: &str) -> Result<CloudMember, CloudFailure> {
        Self::read(Self::send(self.request(&self.quick, Method::GET, "/v1/me", Some(token))).await?).await
    }

    pub async fn remove_device(&self, id: &str, token: &str) -> Result<(), CloudFailure> {
        Self::send(self.request(&self.quick, Method::DELETE, &format!("/v1/devices/{id}"), Some(token))).await?;
        Ok(())
    }

    pub async fn pull(&self, since: i64, only: Option<SyncCollection>, token: &str) -> Result<SyncPage, CloudFailure> {
        let only = only.map(|c| format!("&collection={}", c.as_str())).unwrap_or_default();
        let path = format!("/v1/sync?since={since}{only}");
        Self::read(Self::send(self.request(&self.quick, Method::GET, &path, Some(token))).await?).await
    }

    pub async fn push(&self, changes: &[SyncChange], key_id: &str, token: &str) -> Result<Pushed, CloudFailure> {
        let body = serde_json::json!({ "keyId": key_id, "changes": changes });
        Self::read(Self::send(self.request(&self.quick, Method::POST, "/v1/sync", Some(token)).json(&body)).await?).await
    }

    /// Says when another device changed something.
    pub async fn events(&self, token: &str) -> Result<CloudEvents, CloudFailure> {
        let response = Self::send(self.request(&self.streams, Method::GET, "/v1/events", Some(token))).await?;
        Ok(CloudEvents { response, line: Vec::new() })
    }
}

pub struct CloudEvents {
    response: Response,
    line: Vec<u8>,
}

impl CloudEvents {
    /// Waits for the next one. `None` when the connection ends.
    pub async fn next(&mut self) -> Option<()> {
        while let Ok(Some(chunk)) = self.response.chunk().await {
            let mut new = false;
            for byte in chunk {
                if byte != b'\n' {
                    self.line.push(byte);
                    continue;
                }
                new |= self.line.starts_with(b"data:");
                self.line.clear();
            }
            if new {
                return Some(());
            }
        }
        None
    }
}
