//! How a second process (the browser's host, or a second launch) reaches the running app:
//! one JSON line each way over loopback, authenticated by a token only this user can read.
use crate::core::Core;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt};

const MAX_REQUEST: u64 = 4 << 20;

#[derive(Serialize, Deserialize)]
struct Instance {
    port: u16,
    token: String,
}

pub async fn serve(core: Arc<Core>, data: &Path) -> std::io::Result<()> {
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await?;
    let mut raw = [0u8; 32];
    getrandom::fill(&mut raw).map_err(|e| std::io::Error::other(e.to_string()))?;
    let token: String = raw.iter().map(|b| format!("{b:02x}")).collect();
    let instance = Instance { port: listener.local_addr()?.port(), token: token.clone() };
    crate::util::write_atomic(&data.join("instance.json"), &serde_json::to_vec(&instance)?)?;
    loop {
        let Ok((mut socket, _)) = listener.accept().await else { continue };
        let (core, token) = (core.clone(), token.clone());
        tokio::spawn(async move {
            let (read, mut write) = socket.split();
            let mut line = String::new();
            let mut reader = tokio::io::BufReader::new(read.take(MAX_REQUEST));
            let got = tokio::time::timeout(Duration::from_secs(10), reader.read_line(&mut line)).await;
            if !matches!(got, Ok(Ok(n)) if n > 0) {
                return;
            }
            let Ok(req) = serde_json::from_str::<Value>(&line) else { return };
            if req["token"].as_str() != Some(token.as_str()) {
                return;
            }
            let mut out = core.handle_browser(req["body"].clone()).await.to_string();
            out.push('\n');
            let _ = write.write_all(out.as_bytes()).await;
        });
    }
}

/// The request for what Windows passed on the command line: a magnet link or a .torrent file.
/// The file is copied, because the running app only reads from its own folder.
pub fn hand_in(data: &Path, arg: &str) -> Option<Value> {
    if crate::torrent::is_magnet(arg) {
        return Some(json!({"cmd": "open_torrent", "url": arg}));
    }
    let path = Path::new(arg);
    if !path.extension()?.eq_ignore_ascii_case("torrent") {
        return None;
    }
    let name = format!("in-{}-{}.torrent", std::process::id(), crate::util::now());
    let small = std::fs::metadata(path).is_ok_and(|m| m.len() <= crate::torrent::MAX_FILE as u64);
    if small {
        let bytes = std::fs::read(path).unwrap_or_default();
        let _ = std::fs::write(data.join("torrents").join(&name), bytes);
    }
    // When the copy failed the app cannot read it either, and says so.
    Some(json!({"cmd": "open_torrent", "file": name}))
}

/// None when the app is not running.
pub fn send(data: &Path, body: &Value) -> Option<Value> {
    let inst: Instance = serde_json::from_slice(&std::fs::read(data.join("instance.json")).ok()?).ok()?;
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], inst.port));
    let mut s = std::net::TcpStream::connect_timeout(&addr, Duration::from_millis(800)).ok()?;
    s.set_read_timeout(Some(Duration::from_secs(180))).ok()?;
    let mut line = json!({"token": inst.token, "body": body}).to_string();
    line.push('\n');
    s.write_all(line.as_bytes()).ok()?;
    let mut answer = String::new();
    BufReader::new(s).read_line(&mut answer).ok()?;
    serde_json::from_str(&answer).ok()
}
