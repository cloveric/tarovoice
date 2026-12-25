//! The browser brings the answer of a sign-in back to this computer (RFC 8252): 清语 listens for one visit.

use std::time::Duration;

use qingyu_core::{resolved_interface_language, ui_text, InterfaceLanguage, WebSignIn, WebSignInFailure};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinSet;
use tokio::time::timeout;

const NOT_FOUND: &[u8] = b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";

/// The page that waits for its answer.
pub struct Browser(TcpStream);

impl Browser {
    pub async fn say(mut self, signed_in: bool) {
        let text = ui_text(if signed_in { "已登录，可以关掉这个页面，回到清语。" } else { "没有登录成功，请回到清语再试一次。" });
        let language = match resolved_interface_language() {
            InterfaceLanguage::En => "en",
            InterfaceLanguage::Ja => "ja",
            _ => "zh-Hans",
        };
        let page = format!(
            "<!doctype html><html lang=\"{language}\"><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width\"><title>TaroVoice</title>\
             <style>:root{{color-scheme:light dark}}body{{font:18px system-ui;display:grid;place-items:center;height:90vh;margin:0 24px}}</style><p>{text}</p></html>"
        );
        let head = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\n\
             Referrer-Policy: no-referrer\r\nContent-Security-Policy: default-src 'none'; style-src 'unsafe-inline'\r\nConnection: close\r\n\r\n",
            page.len()
        );
        reply(&mut self.0, &[head.as_bytes(), page.as_bytes()].concat()).await;
    }
}

async fn reply(stream: &mut TcpStream, answer: &[u8]) {
    let _ = timeout(Duration::from_secs(3), async {
        stream.write_all(answer).await?;
        stream.shutdown().await
    })
    .await;
}

/// Waits for the visit that belongs to `web`. Anybody else gets nothing.
pub async fn answer(listener: TcpListener, web: &WebSignIn) -> (Result<String, WebSignInFailure>, Browser) {
    let origin = web.redirect.trim_end_matches("/signed-in");
    let mut visits = JoinSet::new();
    loop {
        tokio::select! {
            visit = listener.accept() => match visit {
                // Browsers also open connections they do not use, so one after the other could wait for ever.
                Ok((stream, _)) => drop(visits.spawn(timeout(Duration::from_secs(10), path(stream)))),
                Err(_) => tokio::time::sleep(Duration::from_millis(100)).await,
            },
            Some(visit) = visits.join_next(), if !visits.is_empty() => {
                let Ok(Ok(Some((path, mut stream)))) = visit else { continue };
                match web.code(&format!("{origin}{path}")) {
                    Err(WebSignInFailure::SomebodyElse) => reply(&mut stream, NOT_FOUND).await,
                    code => return (code, Browser(stream)),
                }
            }
        }
    }
}

/// What a GET asks for. Empty for anything else.
async fn path(mut stream: TcpStream) -> Option<(String, TcpStream)> {
    let mut head = Vec::new();
    while !head.windows(4).any(|end| end == b"\r\n\r\n") {
        if head.len() > 16_384 || stream.read_buf(&mut head).await.ok()? == 0 {
            return None;
        }
    }
    let line = String::from_utf8_lossy(&head[..head.iter().position(|b| *b == b'\r')?]).into_owned();
    let path = line.strip_prefix("GET ").and_then(|rest| rest.split(' ').next()).unwrap_or_default();
    Some((path.into(), stream))
}
