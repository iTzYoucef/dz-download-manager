//! Torrents from a real peer on this computer, found through a tracker of our own.
use dzdm_core::core::Core;
use librqbit::spawn_utils::BlockingSpawner;
use librqbit::{create_torrent, AddTorrent, AddTorrentOptions, CreateTorrentOptions, ListenerMode, ListenerOptions, Session, SessionOptions};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

fn noise(len: usize, mut x: u64) -> Vec<u8> {
    (0..len)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x as u8
        })
        .collect()
}

struct Swarm {
    dir: PathBuf,
    bytes: Vec<u8>,
    hash: String,
    tracker: String,
    _seed: Arc<Session>,
}

/// Shares `files` (relative to the torrent's folder), slowly when `kb` is set.
async fn swarm(test: &str, files: &[(&str, usize)], kb: u32) -> Swarm {
    std::env::set_var("DZDM_NO_DHT", "1");
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(test);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("data")).unwrap();
    std::fs::create_dir_all(dir.join("out")).unwrap();
    let source = dir.join("seed").join("My Pack");
    for (n, (f, len)) in files.iter().enumerate() {
        let p = source.join(f);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, noise(*len, n as u64 + 77)).unwrap();
    }
    let tcp = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let tracker = format!("http://{}/announce", tcp.local_addr().unwrap());
    let seed = Session::new_with_opts(
        dir.join("seed"),
        SessionOptions {
            dht: None,
            disable_trackers: true,
            disable_local_service_discovery: true,
            listen: Some(ListenerOptions { mode: ListenerMode::TcpOnly, listen_addr: "127.0.0.1:0".parse().unwrap(), ..Default::default() }),
            ratelimits: librqbit::limits::LimitsConfig { upload_bps: std::num::NonZeroU32::new(kb * 1024), download_bps: None },
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let port = seed.listen_addr().unwrap().port();
    tokio::spawn(async move {
        loop {
            let (mut s, _) = tcp.accept().await.unwrap();
            let mut buf = [0u8; 4096];
            let _ = s.read(&mut buf).await;
            let mut body = b"d8:intervali60e5:peers6:\x7f\0\0\x01".to_vec();
            body.extend(port.to_be_bytes());
            body.push(b'e');
            let head = format!("HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n", body.len());
            let _ = s.write_all(&[head.as_bytes(), &body].concat()).await;
        }
    });
    let path = if files.len() == 1 { source.join(files[0].0) } else { source.clone() };
    let options = CreateTorrentOptions { trackers: vec![tracker.clone()], piece_length: Some(65536), ..Default::default() };
    let made = create_torrent(&path, options, &BlockingSpawner::new(1)).await.unwrap();
    let bytes = made.as_bytes().unwrap();
    let handle = seed
        .add_torrent(
            AddTorrent::from_bytes(bytes.clone()),
            Some(AddTorrentOptions { overwrite: true, output_folder: Some(source.to_str().unwrap().into()), ..Default::default() }),
        )
        .await
        .unwrap()
        .into_handle()
        .unwrap();
    handle.wait_until_completed().await.unwrap();
    Swarm { dir, bytes: bytes.to_vec(), hash: made.info_hash().as_string(), tracker, _seed: seed }
}

impl Swarm {
    fn core(&self) -> Arc<Core> {
        Core::new(self.dir.join("data"), Box::new(|_| {}))
    }
    fn magnet(&self) -> String {
        format!("magnet:?xt=urn:btih:{}&dn=Some+Name&tr={}", self.hash, self.tracker.replace(':', "%3A").replace('/', "%2F"))
    }
    fn out(&self, f: &str) -> PathBuf {
        self.dir.join("out").join(f)
    }
    fn same(&self, f: &str, out: &str) {
        let a = std::fs::read(self.dir.join("seed").join("My Pack").join(f)).unwrap();
        assert!(a == std::fs::read(self.out(out)).unwrap(), "{f} differs");
    }
    async fn setup(&self, core: &Arc<Core>) {
        call(core, json!({"cmd": "settings_set", "settings": {"dir": self.dir.join("out"), "by_category": false}})).await;
    }
    /// The way a file opened in Explorer arrives.
    async fn open(&self, core: &Arc<Core>) -> Value {
        let file = self.dir.join("given.torrent");
        std::fs::write(&file, &self.bytes).unwrap();
        let req = dzdm_core::ipc::hand_in(&self.dir.join("data"), file.to_str().unwrap()).unwrap();
        core.handle_browser(req).await
    }
}

async fn call(core: &Arc<Core>, v: Value) -> Value {
    let r = core.handle(v).await;
    assert_eq!(r["ok"], true, "{r}");
    r
}
async fn row(core: &Arc<Core>, id: &Value) -> Value {
    let l = call(core, json!({"cmd": "list"})).await;
    l["items"].as_array().unwrap().iter().find(|i| i["id"] == *id).cloned().unwrap_or(Value::Null)
}
async fn until(core: &Arc<Core>, id: &Value, what: &str, test: impl Fn(&Value) -> bool) -> Value {
    for _ in 0..600 {
        let r = row(core, id).await;
        if test(&r) {
            return r;
        }
        assert_ne!(r["status"], "error", "{r}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("never {what}: {}", row(core, id).await);
}

#[tokio::test(flavor = "multi_thread")]
async fn opened_file_with_some_files_picked() {
    let s = swarm("t_pick", &[("a.bin", 300_000), ("sub/b.bin", 500_000), ("c.txt", 1000)], 0).await;
    let core = s.core();
    s.setup(&core).await;
    // Somebody else's folder with the same name stays as it is.
    std::fs::create_dir_all(s.out("My Pack")).unwrap();
    std::fs::write(s.out("My Pack").join("a.bin"), "mine").unwrap();
    let r = s.open(&core).await;
    assert_eq!(r["ok"], true, "{r}");
    let id = &r["id"];
    let p = row(&core, id).await;
    assert_eq!((p["status"].as_str(), p["name"].as_str(), p["category"].as_str()), (Some("pending"), Some("My Pack"), Some("torrent")));
    assert_eq!(s.open(&core).await["ok"], false, "the same torrent twice");
    let files = call(&core, json!({"cmd": "torrent_files", "id": id})).await["files"].clone();
    let find = |f: &str| files.as_array().unwrap().iter().find(|x| x["path"] == f).unwrap()["n"].clone();
    let none = core.handle(json!({"cmd": "confirm", "id": id, "files": []})).await;
    assert_eq!(none["ok"], false);
    call(&core, json!({"cmd": "confirm", "id": id, "files": [find("a.bin"), find(r"sub\b.bin")]})).await;
    let d = until(&core, id, "done", |r| r["status"] == "done").await;
    assert_eq!((d["size"].as_u64(), d["name"].as_str()), (Some(800_000), Some("My Pack (1)")));
    s.same("a.bin", "My Pack (1)/a.bin");
    s.same("sub/b.bin", "My Pack (1)/sub/b.bin");
    assert!(!s.out("My Pack (1)/c.txt").exists());
    assert_eq!(std::fs::read(s.out("My Pack/a.bin")).unwrap(), b"mine");
    // Deleting leaves what the user added.
    std::fs::write(s.out("My Pack (1)/note.txt"), "x").unwrap();
    call(&core, json!({"cmd": "delete", "id": id, "files": true})).await;
    assert!(s.out("My Pack (1)/note.txt").exists() && !s.out("My Pack (1)/sub").exists());
    assert_eq!(std::fs::read_dir(s.dir.join("data/torrents")).unwrap().count(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn magnet_finds_its_files_and_finishes() {
    let s = swarm("t_magnet", &[("film.mkv", 700_000)], 0).await;
    let core = s.core();
    s.setup(&core).await;
    let r = core.handle_browser(json!({"cmd": "add_torrent", "url": s.magnet(), "ask": true})).await;
    assert_eq!(r["ok"], true, "{r}");
    let id = &r["id"];
    assert_eq!(row(&core, id).await["name"], "Some Name");
    let p = until(&core, id, "described", |r| r["files_known"] == true).await;
    assert_eq!((p["status"].as_str(), p["name"].as_str(), p["size"].as_u64()), (Some("pending"), Some("film.mkv"), Some(700_000)));
    call(&core, json!({"cmd": "confirm", "id": id, "name": "renamed.mkv"})).await;
    until(&core, id, "done", |r| r["status"] == "done").await;
    s.same("film.mkv", "renamed.mkv");
}

#[tokio::test(flavor = "multi_thread")]
async fn pause_resume_and_restart() {
    let s = swarm("t_resume", &[("big.bin", 6_000_000)], 1000).await;
    let core = s.core();
    s.setup(&core).await;
    // Without asking: the description is fetched by the download itself.
    let id = &call(&core, json!({"cmd": "add_torrent", "url": s.magnet()})).await["id"];
    let r = until(&core, id, "running", |r| r["downloaded"].as_u64() > Some(1_000_000)).await;
    assert!(r["speed"].as_u64() > Some(0) && r["conns"] == 1, "{r}");
    call(&core, json!({"cmd": "pause", "id": id})).await;
    tokio::time::sleep(Duration::from_millis(1500)).await;
    let had = row(&core, id).await;
    assert!(had["downloaded"].as_u64() > Some(1_000_000), "{had}");
    tokio::time::sleep(Duration::from_millis(700)).await;
    assert_eq!(row(&core, id).await["downloaded"], had["downloaded"], "paused means paused");
    call(&core, json!({"cmd": "resume", "id": id})).await;
    let more = had["downloaded"].as_u64().unwrap() + 1_000_000;
    until(&core, id, "going on", |r| r["downloaded"].as_u64() > Some(more)).await;
    call(&core, json!({"cmd": "pause", "id": id})).await;
    tokio::time::sleep(Duration::from_millis(1000)).await;
    core.shutdown();
    drop(core);

    let core = s.core();
    let kept = row(&core, id).await;
    assert!(kept["status"] == "paused" && kept["downloaded"].as_u64() > Some(more), "{kept}");
    call(&core, json!({"cmd": "resume", "id": id})).await;
    until(&core, id, "checked", |r| r["status"] == "running" && r["stage"] == "" && r["conns"] == 1).await;
    assert!(row(&core, id).await["downloaded"].as_u64() > Some(more - 200_000), "kept what it had");
    until(&core, id, "done", |r| r["status"] == "done").await;
    s.same("big.bin", "big.bin");
}

#[tokio::test(flavor = "multi_thread")]
async fn limits_and_bad_input() {
    let s = swarm("t_limit", &[("big.bin", 3_000_000)], 0).await;
    let core = s.core();
    s.setup(&core).await;
    call(&core, json!({"cmd": "settings_set", "settings": {"limit_kb": 300}})).await;
    let id = &call(&core, json!({"cmd": "add_torrent", "url": s.magnet()})).await["id"];
    until(&core, id, "running", |r| r["downloaded"].as_u64() > Some(0)).await;
    tokio::time::sleep(Duration::from_secs(3)).await;
    let got = row(&core, id).await["downloaded"].as_u64().unwrap();
    assert!((600_000..1_900_000).contains(&got), "{got}");
    call(&core, json!({"cmd": "delete", "id": id})).await;
    assert!(!s.out("big.bin").exists());
    for bad in [
        json!({"cmd": "add_torrent", "url": "magnet:?dn=nothing"}),
        json!({"cmd": "open_torrent", "file": "../settings.json"}),
        json!({"cmd": "open_torrent", "file": r"C:\Windows\win.ini"}),
        json!({"cmd": "make_default"}),
        json!({"cmd": "torrent_files", "id": id}),
    ] {
        assert_eq!(core.handle_browser(bad.clone()).await["ok"], false, "{bad}");
    }
}
