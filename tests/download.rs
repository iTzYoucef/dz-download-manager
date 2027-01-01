//! Real downloads against a local server that misbehaves in the ways real ones do.
use dzdm_core::core::Core;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

#[derive(Clone, Default)]
struct Behaviour {
    no_ranges: bool,
    /// Chunked answer without a length.
    unknown_size: bool,
    /// Close the connection after this many bytes, for the first `drops` responses.
    drop_after: usize,
    drops: usize,
    /// More connections than this get a 503.
    max_conns: usize,
    delay_ms: u64,
    html: bool,
}

struct Server {
    url: String,
    peak: Arc<AtomicUsize>,
    requests: Arc<AtomicUsize>,
}

fn body(len: usize) -> Vec<u8> {
    let mut x = 0x9E3779B97F4A7C15u64;
    (0..len)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x as u8
        })
        .collect()
}

async fn serve(data: Vec<u8>, b: Behaviour) -> Server {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/some/file.bin", listener.local_addr().unwrap());
    let (peak, requests, open) = <(Arc<AtomicUsize>, Arc<AtomicUsize>, Arc<AtomicUsize>)>::default();
    let (p, r, data) = (peak.clone(), requests.clone(), Arc::new(data));
    tokio::spawn(async move {
        loop {
            let (mut s, _) = listener.accept().await.unwrap();
            let (p, r, open, data, b) = (p.clone(), r.clone(), open.clone(), data.clone(), b.clone());
            tokio::spawn(async move {
                let mut head = Vec::new();
                let mut buf = [0u8; 2048];
                while !head.windows(4).any(|w| w == b"\r\n\r\n") {
                    match s.read(&mut buf).await {
                        Ok(n) if n > 0 => head.extend_from_slice(&buf[..n]),
                        _ => return,
                    }
                }
                let head = String::from_utf8_lossy(&head).to_lowercase();
                let nth = r.fetch_add(1, SeqCst);
                let now = open.fetch_add(1, SeqCst) + 1;
                p.fetch_max(now, SeqCst);
                let _ = answer(&mut s, &head, nth, now, &data, &b).await;
                open.fetch_sub(1, SeqCst);
            });
        }
    });
    Server { url, peak, requests }
}

async fn answer(s: &mut tokio::net::TcpStream, head: &str, nth: usize, open: usize, data: &[u8], b: &Behaviour) -> std::io::Result<()> {
    if b.max_conns > 0 && open > b.max_conns {
        return s.write_all(b"HTTP/1.1 503 Busy\r\ncontent-length: 0\r\nconnection: close\r\n\r\n").await;
    }
    if b.html {
        return s.write_all(b"HTTP/1.1 200 OK\r\ncontent-type: text/html\r\ncontent-length: 5\r\nconnection: close\r\n\r\nlogin").await;
    }
    if b.unknown_size {
        s.write_all(b"HTTP/1.1 200 OK\r\ntransfer-encoding: chunked\r\nconnection: close\r\n\r\n").await?;
        for c in data.chunks(65536) {
            s.write_all(format!("{:x}\r\n", c.len()).as_bytes()).await?;
            s.write_all(c).await?;
            s.write_all(b"\r\n").await?;
        }
        return s.write_all(b"0\r\n\r\n").await;
    }
    let range = head.lines().find_map(|l| l.strip_prefix("range: bytes=")).filter(|_| !b.no_ranges);
    let (mut from, mut to) = (0, data.len());
    let status = match range.and_then(|r| r.trim().split_once('-')) {
        Some((a, z)) => {
            from = a.parse().unwrap();
            to = z.parse::<usize>().map_or(data.len(), |z| z + 1);
            format!("206 Partial\r\ncontent-range: bytes {from}-{}/{}", to - 1, data.len())
        }
        None => "200 OK".into(),
    };
    s.write_all(format!("HTTP/1.1 {status}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n", to - from).as_bytes()).await?;
    let mut sent = 0;
    for c in data[from..to].chunks(65536) {
        if nth < b.drops && sent >= b.drop_after {
            return Ok(());
        }
        s.write_all(c).await?;
        sent += c.len();
        if b.delay_ms > 0 {
            tokio::time::sleep(Duration::from_millis(b.delay_ms)).await;
        }
    }
    Ok(())
}

struct Env {
    dir: PathBuf,
    core: Arc<Core>,
}

async fn open(name: &str) -> Env {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let core = Core::new(dir.join("data"), Box::new(|_| {}));
    Env { dir, core }
}

async fn env(name: &str) -> Env {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("data")).unwrap();
    std::fs::create_dir_all(dir.join("out")).unwrap();
    let e = open(name).await;
    e.call(json!({"cmd": "settings_set", "settings": {"dir": dir.join("out"), "by_category": false}})).await;
    e
}

impl Env {
    async fn call(&self, v: Value) -> Value {
        let r = self.core.handle(v).await;
        assert_eq!(r["ok"], true, "{r}");
        r
    }
    async fn row(&self, id: &Value) -> Value {
        let l = self.call(json!({"cmd": "list"})).await;
        l["items"].as_array().unwrap().iter().find(|i| i["id"] == *id).cloned().unwrap_or(Value::Null)
    }
    async fn wait(&self, id: &Value, status: &str) -> Value {
        for _ in 0..600 {
            let r = self.row(id).await;
            if r["status"] == status {
                return r;
            }
            assert!(!(r["status"] == "error" && status != "error"), "{r}");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("timeout: {}", self.row(id).await);
    }
    async fn add(&self, url: &str) -> Value {
        self.call(json!({"cmd": "add", "url": url})).await["id"].clone()
    }
    fn file(&self, name: &str) -> Vec<u8> {
        std::fs::read(self.dir.join("out").join(name)).unwrap()
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn splits_and_matches() {
    let (e, data) = (env("split").await, body(12_345_678));
    let s = serve(data.clone(), Behaviour { delay_ms: 5, ..Default::default() }).await;
    let id = e.add(&s.url).await;
    e.wait(&id, "done").await;
    assert!(e.file("file.bin") == data);
    assert!(s.peak.load(SeqCst) >= 6, "peak {}", s.peak.load(SeqCst));
    let out: Vec<_> = std::fs::read_dir(e.dir.join("out")).unwrap().collect();
    assert_eq!(out.len(), 1, "no temporary files left");
    // The same link again must not overwrite the first file.
    let id = e.add(&s.url).await;
    assert_eq!(e.wait(&id, "done").await["name"], "file (1).bin");
}

#[tokio::test(flavor = "multi_thread")]
async fn survives_dropped_connections() {
    let (e, data) = (env("drops").await, body(8_000_000));
    let s = serve(data.clone(), Behaviour { drop_after: 200_000, drops: 10, ..Default::default() }).await;
    let id = e.add(&s.url).await;
    e.wait(&id, "done").await;
    assert!(e.file("file.bin") == data);
    assert!(s.requests.load(SeqCst) > 10);
}

#[tokio::test(flavor = "multi_thread")]
async fn respects_connection_cap() {
    let (e, data) = (env("cap").await, body(8_000_000));
    let s = serve(data.clone(), Behaviour { max_conns: 2, delay_ms: 3, ..Default::default() }).await;
    let id = e.add(&s.url).await;
    e.wait(&id, "done").await;
    assert!(e.file("file.bin") == data);
}

#[tokio::test(flavor = "multi_thread")]
async fn no_ranges_restarts_from_zero() {
    let (e, data) = (env("noranges").await, body(3_000_000));
    let s = serve(data.clone(), Behaviour { no_ranges: true, drop_after: 500_000, drops: 2, ..Default::default() }).await;
    let id = e.add(&s.url).await;
    let r = e.wait(&id, "done").await;
    assert_eq!(r["resumable"], false);
    assert!(e.file("file.bin") == data);
}

#[tokio::test(flavor = "multi_thread")]
async fn unknown_size() {
    let (e, data) = (env("unknown").await, body(3_000_000));
    let s = serve(data.clone(), Behaviour { unknown_size: true, ..Default::default() }).await;
    let id = e.add(&s.url).await;
    assert_eq!(e.wait(&id, "done").await["size"], 3_000_000);
    assert!(e.file("file.bin") == data);
}

#[tokio::test(flavor = "multi_thread")]
async fn pause_restart_resume() {
    let (e, data) = (env("resume").await, body(20_000_000));
    let s = serve(data.clone(), Behaviour { delay_ms: 60, ..Default::default() }).await;
    let id = e.add(&s.url).await;
    while e.row(&id).await["downloaded"].as_u64().unwrap() < 4_000_000 {
        tokio::time::sleep(Duration::from_millis(30)).await;
    }
    e.call(json!({"cmd": "pause", "id": id})).await;
    tokio::time::sleep(Duration::from_millis(1200)).await;
    let paused = e.row(&id).await;
    assert_eq!(paused["status"], "paused");
    let had = paused["downloaded"].as_u64().unwrap();
    assert!(had >= 4_000_000 && had < 20_000_000, "{had}");
    e.core.shutdown();

    // A new process: everything comes from disk.
    let e = open("resume").await;
    let r = e.row(&id).await;
    assert_eq!((r["status"].as_str(), r["downloaded"].as_u64()), (Some("paused"), Some(had)));
    e.call(json!({"cmd": "resume", "id": id})).await;
    tokio::time::sleep(Duration::from_millis(250)).await;
    assert!(e.row(&id).await["downloaded"].as_u64().unwrap() >= had, "kept what it had");
    e.wait(&id, "done").await;
    assert!(e.file("file.bin") == data);
}

#[tokio::test(flavor = "multi_thread")]
async fn limit_delete_and_login_page() {
    let (e, data) = (env("misc").await, body(4_000_000));
    let s = serve(data, Behaviour::default()).await;
    e.call(json!({"cmd": "settings_set", "settings": {"dir": e.dir.join("out"), "by_category": false, "limit_kb": 500}})).await;
    let id = e.add(&s.url).await;
    tokio::time::sleep(Duration::from_secs(3)).await;
    let got = e.row(&id).await["downloaded"].as_u64().unwrap();
    assert!((900_000..2_200_000).contains(&got), "{got}");
    e.call(json!({"cmd": "delete", "id": id})).await;
    assert!(e.row(&id).await.is_null());
    assert_eq!(std::fs::read_dir(e.dir.join("out")).unwrap().count(), 0);

    let s = serve(vec![], Behaviour { html: true, ..Default::default() }).await;
    let r = e.call(json!({"cmd": "add", "url": s.url, "name": "movie.zip"})).await;
    e.wait(&r["id"], "error").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn own_limit_details_and_completion() {
    std::env::set_var("DZDM_NO_SHUTDOWN", "1");
    let (e, data) = (env("details").await, body(4_000_000));
    let s = serve(data.clone(), Behaviour { delay_ms: 5, ..Default::default() }).await;
    let id = e.add(&s.url).await;
    e.call(json!({"cmd": "limit", "id": id, "kb": 400})).await;
    e.call(json!({"cmd": "on_done", "id": id, "on_done": {"shutdown": true}})).await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    let r = e.row(&id).await;
    assert!(r["downloaded"].as_u64().unwrap() < 2_500_000, "{r}");
    assert!(r["conn"].as_array().unwrap().iter().any(|c| c[1] == "receive"), "{r}");
    e.call(json!({"cmd": "limit", "id": id, "kb": 0})).await;
    e.wait(&id, "done").await;
    assert!(e.file("file.bin") == data);
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(e.call(json!({"cmd": "list"})).await["powering_off"], true);
    e.call(json!({"cmd": "keep_on"})).await;
    assert_eq!(e.call(json!({"cmd": "list"})).await["powering_off"], false);
}

#[tokio::test(flavor = "multi_thread")]
async fn settings_merge_and_languages() {
    let e = env("lang").await;
    let bad = json!({"cmd": "add", "url": "nope"});
    assert!(e.core.handle(bad.clone()).await["error"].as_str().unwrap().starts_with("The link"));
    e.call(json!({"cmd": "settings_set", "settings": {"lang": "ar"}})).await;
    assert!(e.core.handle(bad).await["error"].as_str().unwrap().starts_with("الرابط"));
    let s = e.call(json!({"cmd": "settings"})).await;
    assert_eq!((s["settings"]["by_category"].as_bool(), s["settings"]["lang"].as_str()), (Some(false), Some("ar")));
    let r = e.core.handle(json!({"cmd": "settings_set", "settings": {"sched": true, "sched_start": "25:00"}})).await;
    assert_eq!(r["ok"], false);
}

#[tokio::test(flavor = "multi_thread")]
async fn browser_cannot_use_local_commands() {
    let e = env("browser").await;
    for cmd in ["delete", "settings_set", "open_file", "list"] {
        assert_eq!(e.core.handle_browser(json!({"cmd": cmd, "id": 1})).await["ok"], false);
    }
    assert_eq!(e.core.handle(json!({"cmd": "add", "url": "file:///c:/x"})).await["ok"], false);
}
