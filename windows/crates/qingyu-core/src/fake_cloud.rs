//! TaroVoice Cloud in memory: one owner, any number of devices. It follows the rules of the real server.
//! The app's tests use the same file.
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard};

use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;

#[derive(Clone)]
pub struct Record {
    pub collection: String,
    pub id: String,
    pub seq: i64,
    pub blob: Option<String>,
}

impl Record {
    fn json(&self) -> Value {
        json!({ "collection": self.collection, "id": self.id, "seq": self.seq, "blob": self.blob })
    }
}

/// Answers instead of the server: status and body. Told the request and how often it came.
pub type Answer = fn(&str, usize) -> Option<(u16, Value)>;

pub struct State {
    pub records: BTreeMap<String, Record>,
    pub seq: i64,
    pub purged: i64,
    pub active: bool,
    pub readable: bool,
    pub page_size: usize,
    pub requests: Vec<String>,
    pub answer: Option<Answer>,
    pub key_id: Option<String>,
    pub recovery: Option<String>,
    /// Of the device that needs the key: its `commitment`, `answer`, `publicKey`, `number` and `sealed`.
    pub waiting: Option<Value>,
}

pub struct FakeCloud {
    pub base: String,
    state: Arc<Mutex<State>>,
    news: Arc<watch::Sender<()>>,
}

impl FakeCloud {
    pub async fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let cloud = Self {
            base: format!("http://{}", listener.local_addr().unwrap()),
            state: Arc::new(Mutex::new(State {
                records: BTreeMap::new(),
                seq: 0,
                purged: 0,
                active: true,
                readable: true,
                page_size: 500,
                requests: Vec::new(),
                answer: None,
                key_id: None,
                recovery: None,
                waiting: None,
            })),
            news: Arc::new(watch::channel(()).0),
        };
        let (state, news) = (cloud.state.clone(), cloud.news.clone());
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                tokio::spawn(serve(stream, state.clone(), news.clone()));
            }
        });
        cloud
    }

    pub fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap()
    }

    pub fn count(&self, request: &str) -> usize {
        self.state().requests.iter().filter(|r| r.as_str() == request).count()
    }

    pub fn tell(&self) {
        self.news.send_replace(());
    }
}

async fn serve(stream: TcpStream, state: Arc<Mutex<State>>, news: Arc<watch::Sender<()>>) -> Option<()> {
    let mut stream = BufReader::new(stream);
    let (mut line, mut length) = (String::new(), 0);
    stream.read_line(&mut line).await.ok()?;
    let mut parts = line.split(' ');
    let (method, target) = (parts.next()?.to_string(), parts.next()?.to_string());
    loop {
        let mut header = String::new();
        stream.read_line(&mut header).await.ok()?;
        if header.trim().is_empty() {
            break;
        }
        if let Some(value) = header.to_ascii_lowercase().strip_prefix("content-length:") {
            length = value.trim().parse().ok()?;
        }
    }
    let mut body = vec![0; length];
    stream.read_exact(&mut body).await.ok()?;
    let (path, query) = target.split_once('?').unwrap_or((&target, ""));
    let request = format!("{method} {path}");
    let mut news = news.subscribe();
    let (status, answer) = {
        let mut state = state.lock().unwrap();
        state.requests.push(request.clone());
        let again = state.requests.iter().filter(|r| **r == request).count();
        let instead = state.answer.and_then(|answer| answer(&request, again));
        instead.unwrap_or_else(|| handle(&mut state, &request, query, &serde_json::from_slice(&body).unwrap_or_default()))
    };
    let mut stream = stream.into_inner();
    if request == "GET /v1/events" && status == 200 {
        stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n: hello\n\n").await.ok()?;
        while news.changed().await.is_ok() {
            stream.write_all(b"event: change\ndata: 1\n\n").await.ok()?;
        }
        return None;
    }
    let answer = answer.to_string();
    let head = format!("HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", answer.len());
    stream.write_all(&[head.as_bytes(), answer.as_bytes()].concat()).await.ok()
}

fn handle(state: &mut State, request: &str, query: &str, body: &Value) -> (u16, Value) {
    let asked = |name: &str| query.split('&').find_map(|part| part.strip_prefix(name)?.strip_prefix('='));
    match request {
        "GET /v1/sync" if !state.readable => (402, json!({ "error": "membership_required" })),
        "GET /v1/sync" => {
            let since: i64 = asked("since").unwrap().parse().unwrap();
            let reset = since > 0 && (asked("full").is_none() && since < state.purged || since > state.seq);
            let mut all: Vec<&Record> = state
                .records
                .values()
                .filter(|r| r.seq > if reset { 0 } else { since } && asked("collection").is_none_or(|only| r.collection == only))
                .collect();
            all.sort_by_key(|r| r.seq);
            let more = all.len() > state.page_size;
            all.truncate(state.page_size);
            let seq = if more { all.last().unwrap().seq } else { state.seq };
            (200, json!({ "reset": reset, "records": all.iter().map(|r| r.json()).collect::<Vec<_>>(), "seq": seq, "more": more }))
        }
        "POST /v1/sync" | "GET /v1/events" if !state.active => (402, json!({ "error": "membership_required" })),
        "POST /v1/sync" if state.key_id.as_ref().is_some_and(|id| body["keyId"] != **id) => (409, json!({ "error": "key_changed" })),
        "POST /v1/sync" => {
            let mut results = Vec::new();
            for change in body["changes"].as_array().unwrap() {
                let (collection, id) = (change["collection"].as_str().unwrap(), change["id"].as_str().unwrap());
                let name = format!("{collection} {id}");
                if let Some(old) = state.records.get(&name) {
                    if old.seq != change["base"].as_i64().unwrap() && collection != "clipboard" {
                        results.push(json!({ "id": id, "conflict": old.json() }));
                        continue;
                    }
                }
                state.seq += 1;
                let blob = change["blob"].as_str().map(Into::into);
                state.records.insert(name, Record { collection: collection.into(), id: id.into(), seq: state.seq, blob });
                results.push(json!({ "id": id, "seq": state.seq }));
            }
            (200, json!({ "seq": state.seq, "results": results }))
        }
        "GET /v1/events" => (200, Value::Null),
        "GET /v1/me" => {
            let until = state.active.then_some("2099-01-01T00:00:00.000Z");
            let device = json!({ "id": "this", "name": "PC", "platform": "windows", "lastSeenAt": "2026-12-25T00:00:00.000Z", "isThis": true });
            let membership = json!({ "active": state.active, "readable": state.readable, "until": until, "sources": [] });
            (200, json!({ "accountId": "account", "keyId": state.key_id, "membership": membership, "devices": [device] }))
        }
        "DELETE /v1/devices/this" => (200, json!({})),
        "POST /v1/session/web" if body["code"] == "code" => (200, json!({ "accountId": "account", "deviceId": "this", "deviceToken": "token", "keyId": state.key_id })),
        "PUT /v1/key/request" if state.key_id.is_none() => (409, json!({ "error": "no_key" })),
        "PUT /v1/key/request" => {
            state.waiting = Some(json!({ "commitment": body["commitment"], "answer": null, "sealed": null, "by": null }));
            (200, json!({ "expiresAt": "2001-01-01T00:00:00.000Z" }))
        }
        "GET /v1/key/request" if state.waiting.is_some() => (200, state.waiting.clone().unwrap()),
        "PUT /v1/key/request/reveal" => match &mut state.waiting {
            Some(waiting) if !waiting["answer"].is_null() && waiting["publicKey"].is_null() => {
                (waiting["publicKey"], waiting["number"]) = (body["publicKey"].clone(), body["number"].clone());
                (204, Value::Null)
            }
            _ => (404, json!({ "error": "no_request" })),
        },
        "DELETE /v1/key/request" => {
            state.waiting = None;
            (204, Value::Null)
        }
        "PUT /v1/key" if state.key_id.as_ref().is_some_and(|id| body["keyId"] != **id) => (409, json!({ "error": "key_exists" })),
        "PUT /v1/key" | "POST /v1/key/reset" => {
            (state.key_id, state.recovery) = (body["keyId"].as_str().map(Into::into), body["recovery"].as_str().map(Into::into));
            if request.starts_with("POST") {
                state.records.clear();
            }
            (204, Value::Null)
        }
        "GET /v1/key/requests" => match &state.waiting {
            Some(waiting) if waiting["sealed"].is_null() => {
                let answered = if waiting["answer"].is_null() { "no" } else { "here" };
                (200, json!({ "requests": [{ "deviceId": "other", "name": "PC", "platform": "windows", "commitment": waiting["commitment"], "answered": answered,
                    "publicKey": waiting["publicKey"], "number": waiting["number"] }] }))
            }
            _ => (200, json!({ "requests": [] })),
        },
        // The new device has asked again since.
        "POST /v1/key/requests/other/answer" if state.waiting.as_ref().is_none_or(|waiting| waiting["commitment"] != body["commitment"]) => {
            (404, json!({ "error": "no_request" }))
        }
        "POST /v1/key/requests/other/answer" | "POST /v1/key/requests/other/approve" => {
            let key_id = json!(state.key_id);
            let waiting = state.waiting.as_mut().unwrap();
            if request.ends_with("answer") {
                (waiting["answer"], waiting["by"]) = (body["answer"].clone(), json!("iPhone"));
            } else {
                (waiting["sealed"], waiting["keyId"]) = (body["sealed"].clone(), key_id);
            }
            (204, Value::Null)
        }
        "POST /v1/membership/purchases" => {
            state.active = true;
            (200, json!({ "active": true, "until": "2099-01-01T00:00:00.000Z", "sources": [{ "source": body["store"], "until": "2099-01-01T00:00:00.000Z", "renews": true, "active": true }] }))
        }
        "DELETE /v1/me" => (204, Value::Null),
        "GET /v1/key/request" => (404, json!({ "error": "no_request" })),
        "GET /v1/key/recovery" => match &state.recovery {
            Some(recovery) => (200, json!({ "keyId": state.key_id, "recovery": recovery })),
            None => (404, json!({ "error": "no_key" })),
        },
        _ => (404, json!({ "error": "not_found" })),
    }
}
