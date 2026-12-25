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
    /// The device waiting to be let in.
    pub pairing: Option<Value>,
    pub sealed: Option<String>,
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
                pairing: None,
                sealed: None,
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
            stream.write_all(b"event: changed\ndata: {}\n\n").await.ok()?;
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
            let reset = since > 0 && (since < state.purged || since > state.seq);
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
            (200, json!({ "accountId": "account", "keyId": null, "membership": membership, "devices": [device] }))
        }
        "DELETE /v1/devices/this" => (200, json!({})),
        "POST /v1/pairings" => {
            state.pairing = Some(body.clone());
            // As seen by a computer whose clock is wrong.
            (201, json!({ "id": "pairing", "pollToken": "poll", "expiresAt": "2001-01-01T00:00:00.000Z" }))
        }
        "POST /v1/pairings/pairing/claim" => match &state.sealed {
            Some(sealed) => (200, json!({ "accountId": "account", "deviceId": "this", "deviceToken": "token", "sealed": sealed })),
            None => (202, json!({})),
        },
        _ => (404, json!({ "error": "not_found" })),
    }
}
