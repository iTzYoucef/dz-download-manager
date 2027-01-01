//! BitTorrent: .torrent files and magnet links, through librqbit.
use crate::engine::{DlError, Live};
use crate::util;
use bytes::Bytes;
use futures_util::stream::{FuturesUnordered, StreamExt};
use librqbit::api::TorrentIdOrHash;
use librqbit::dht::DhtPersistenceConfig;
use librqbit::limits::LimitsConfig;
use librqbit::storage::{BoxStorageFactory, StorageFactory, StorageFactoryExt, TorrentStorage};
use librqbit::{
    AddTorrent, AddTorrentOptions, AddTorrentResponse, DhtSessionConfig, Magnet, ManagedTorrentShared, Session,
    SessionOptions, TorrentMetadata, TorrentStatsState,
};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::num::NonZeroU32;
use std::os::windows::fs::FileExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering::Relaxed;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// A .torrent file is small; anything bigger than this is something else.
pub const MAX_FILE: usize = 32 << 20;
/// Ways into the public peer network. The library's own two stay silent in about half of the starts.
const ENTRIES: [&str; 5] = [
    "dht.transmissionbt.com:6881",
    "router.bittorrent.com:6881",
    "router.utorrent.com:6881",
    "dht.libtorrent.org:25401",
    "relay.pkarr.org:6881",
];
/// One block of a torrent; a limit below it could never let a block through.
const BLOCK: u64 = 16 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct TFile {
    /// Relative, already safe to use on Windows.
    pub path: PathBuf,
    pub len: u64,
    pub pick: bool,
    /// Filler between files, never written.
    pub pad: bool,
}

/// What the list remembers about a torrent.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Torrent {
    pub hash: String,
    /// In the order of the torrent. Empty until a magnet link found its description.
    pub files: Vec<TFile>,
    /// One file without a folder of its own.
    pub single: bool,
    /// The name on disk is settled and belongs to us.
    pub placed: bool,
    /// The user typed a name or chose a folder.
    pub named: bool,
    pub moved: bool,
}

impl Torrent {
    pub fn size(&self) -> u64 {
        self.files.iter().filter(|f| f.pick).map(|f| f.len).sum()
    }
    /// `root` is the file itself, or the folder that holds the files.
    pub fn paths(&self, root: &Path) -> Vec<PathBuf> {
        self.files.iter().map(|f| if self.single { root.to_path_buf() } else { root.join(&f.path) }).collect()
    }
    pub fn biggest(&self) -> Option<&TFile> {
        self.files.iter().max_by_key(|f| f.len)
    }
    /// Deletes our files, then the folders that became empty. Nothing else in them is touched.
    pub fn erase(&self, root: &Path, which: impl Fn(&TFile) -> bool) -> std::io::Result<()> {
        let mut result = Ok(());
        let mut folders = HashSet::new();
        for (f, p) in self.files.iter().zip(self.paths(root)) {
            if f.pad || !which(f) {
                continue;
            }
            match std::fs::remove_file(&p) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => result = Err(e),
                _ => {}
            }
            if !self.single {
                folders.extend(p.ancestors().skip(1).take_while(|a| a.starts_with(root)).map(Path::to_path_buf));
            }
        }
        let mut folders: Vec<_> = folders.into_iter().collect();
        folders.sort_by_key(|f| std::cmp::Reverse(f.components().count()));
        for f in folders {
            let _ = std::fs::remove_dir(f); // Fails on purpose when something is left inside.
        }
        result
    }
}

pub fn is_magnet(url: &str) -> bool {
    url.trim_start().get(..7).is_some_and(|s| s.eq_ignore_ascii_case("magnet:"))
}

pub fn looks_like_file(name: &str, mime: &str) -> bool {
    name.to_ascii_lowercase().ends_with(".torrent") || mime.to_ascii_lowercase().starts_with("application/x-bittorrent")
}

/// Hash and, when the link carries one, the name.
pub fn read_magnet(url: &str) -> Result<(String, Option<String>), String> {
    let m = Magnet::parse(url.trim()).map_err(|_| "badmagnet")?;
    let hash = m.as_id20().ok_or("badmagnet")?.as_string();
    Ok((hash, m.name.map(|n| util::sanitize(&n))))
}

/// Name and contents of a .torrent file.
pub fn read_file(bytes: &[u8]) -> Result<(String, Torrent), String> {
    let meta = librqbit::torrent_from_bytes(bytes).map_err(|_| "badtorrent")?;
    let hash = meta.info_hash.as_string();
    let info = meta.info.data.validate().map_err(|_| "badtorrent")?;
    let single = info.info().files.is_none();
    let mut seen = HashSet::new();
    let files: Vec<TFile> = info
        .iter_file_details()
        .map(|f| {
            let pad = f.attrs().padding;
            let mut path: PathBuf = f.filename.iter_components().map(|c| util::sanitize(&c)).collect();
            // Two names can become the same one once they are made safe.
            let key = |p: &Path| p.to_string_lossy().to_lowercase();
            if !pad {
                let first = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                let (stem, ext) = util::split_ext(&first);
                for n in 1.. {
                    if seen.insert(key(&path)) {
                        break;
                    }
                    path.set_file_name(format!("{stem} ({n}){ext}"));
                }
            }
            TFile { path, len: f.len, pick: !pad, pad }
        })
        .collect();
    let name = match info.name() {
        Some(n) => util::sanitize(&n),
        None if single => files[0].path.to_string_lossy().into_owned(),
        None => hash.clone(),
    };
    Ok((name, Torrent { hash, files, single, ..Default::default() }))
}

/// Writes only to the paths it was given: names inside a torrent are not to be trusted.
struct Disk {
    paths: Arc<Vec<PathBuf>>,
    open: Mutex<HashMap<usize, Arc<File>>>,
}

impl Disk {
    fn file(&self, id: usize, create: bool) -> anyhow::Result<Arc<File>> {
        let mut open = self.open.lock().unwrap();
        if let Some(f) = open.get(&id) {
            return Ok(f.clone());
        }
        let path = self.paths.get(id).ok_or_else(|| anyhow::anyhow!("no such file"))?;
        if create {
            std::fs::create_dir_all(path.parent().unwrap_or(path))?;
        }
        let f = File::options().read(true).write(true).create(create).truncate(false).open(path)?;
        crate::win::set_sparse(&f);
        let f = Arc::new(f);
        open.insert(id, f.clone());
        Ok(f)
    }
}

impl TorrentStorage for Disk {
    fn init(&mut self, _: &ManagedTorrentShared, _: &TorrentMetadata) -> anyhow::Result<()> {
        Ok(())
    }
    fn pread_exact(&self, id: usize, mut offset: u64, mut buf: &mut [u8]) -> anyhow::Result<()> {
        let f = self.file(id, false)?;
        while !buf.is_empty() {
            let n = f.seek_read(buf, offset)?;
            anyhow::ensure!(n > 0, "end of file");
            buf = &mut buf[n..];
            offset += n as u64;
        }
        Ok(())
    }
    fn pwrite_all(&self, id: usize, mut offset: u64, mut buf: &[u8]) -> anyhow::Result<()> {
        let f = self.file(id, true)?;
        while !buf.is_empty() {
            let n = f.seek_write(buf, offset)?;
            anyhow::ensure!(n > 0, "nothing written");
            buf = &buf[n..];
            offset += n as u64;
        }
        Ok(())
    }
    fn ensure_file_length(&self, id: usize, len: u64) -> anyhow::Result<()> {
        Ok(self.file(id, true)?.set_len(len)?)
    }
    fn remove_file(&self, _: usize, _: &Path) -> anyhow::Result<()> {
        Ok(())
    }
    fn remove_directory_if_empty(&self, _: &Path) -> anyhow::Result<()> {
        Ok(())
    }
    fn take(&self) -> anyhow::Result<Box<dyn TorrentStorage>> {
        let open = std::mem::take(&mut *self.open.lock().unwrap());
        Ok(Box::new(Disk { paths: self.paths.clone(), open: Mutex::new(open) }))
    }
}

#[derive(Clone)]
struct DiskFactory(Arc<Vec<PathBuf>>);

impl StorageFactory for DiskFactory {
    type Storage = Disk;
    fn create(&self, _: &ManagedTorrentShared, _: &TorrentMetadata) -> anyhow::Result<Disk> {
        Ok(Disk { paths: self.0.clone(), open: Default::default() })
    }
    fn clone_box(&self) -> BoxStorageFactory {
        self.clone().boxed()
    }
}

fn bps(bytes: u64) -> Option<NonZeroU32> {
    NonZeroU32::new(if bytes == 0 { 0 } else { bytes.clamp(BLOCK, u32::MAX as u64) as u32 })
}

fn first_line(e: impl std::fmt::Display) -> String {
    e.to_string().lines().next().unwrap_or("").chars().take(200).collect()
}

pub struct Work<'a> {
    pub hash: &'a str,
    /// The .torrent file.
    pub bytes: Vec<u8>,
    pub url: &'a str,
    pub paths: Vec<PathBuf>,
    pub picked: Vec<usize>,
    pub limit: u64,
}

pub struct Engine {
    session: Arc<Session>,
    /// Paused torrents that stay checked, with the limit they were started with.
    held: Mutex<HashMap<String, u64>>,
    limits: Mutex<(u64, u64)>,
}

impl Engine {
    pub async fn start(data: &Path) -> Result<Self, String> {
        // The tests talk to a peer of their own and must not join the public network.
        let dht = std::env::var_os("DZDM_NO_DHT").is_none().then(|| DhtSessionConfig {
            persistence: Some(DhtPersistenceConfig { dump_interval: Some(Duration::from_secs(15)), config_filename: Some(data.join("dht.json")) }),
            bootstrap_addrs: Some(ENTRIES.map(String::from).to_vec()),
            ..Default::default()
        });
        // Nothing listens for strangers: no firewall question and no port opened on the router.
        let options = SessionOptions {
            dht,
            listen: None,
            disable_local_service_discovery: true,
            client_name_and_version: Some(format!("Dz Download Manager {}", env!("CARGO_PKG_VERSION"))),
            ..Default::default()
        };
        let session =
            Session::new_with_opts(data.join("torrents"), options).await.map_err(|e| format!("net:{}", first_line(e)))?;
        // A search that starts while the network is hardly known (1 to 7 nodes) is only repeated
        // up to a minute later, so give it a moment to get to know some.
        if let Some(dht) = session.get_dht() {
            for _ in 0..50 {
                if dht.stats().routing_table_size >= 16 {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        }
        Ok(Self { session, held: Default::default(), limits: Default::default() })
    }

    /// Bytes per second for all torrents together, 0 = no limit.
    pub fn limit(&self, down: u64, up: u64) {
        let mut last = self.limits.lock().unwrap();
        // Setting a limit starts its count again, so only do it for a new value.
        if last.0 != down {
            self.session.ratelimits.set_download_bps(bps(down));
        }
        if last.1 != up {
            self.session.ratelimits.set_upload_bps(bps(up));
        }
        *last = (down, up);
    }

    /// Asks other people for the .torrent file behind a magnet link.
    pub async fn describe(&self, magnet: &str) -> Result<Vec<u8>, String> {
        // One search can get stuck on peers that do not answer: later ones start afresh beside it.
        let mut tries: FuturesUnordered<_> = [0, 8, 25, 60]
            .map(|wait| async move {
                tokio::time::sleep(Duration::from_secs(wait)).await;
                let options = AddTorrentOptions { list_only: true, ..Default::default() };
                self.session.add_torrent(AddTorrent::from_url(magnet.trim()), Some(options)).await
            })
            .into_iter()
            .collect();
        let first = async {
            let mut error = String::from("nopeers");
            while let Some(r) = tries.next().await {
                match r {
                    Ok(AddTorrentResponse::ListOnly(r)) => return Ok(r.torrent_bytes.to_vec()),
                    Ok(_) => {}
                    Err(e) => error = format!("net:{}", first_line(e)),
                }
            }
            Err(error)
        };
        tokio::time::timeout(Duration::from_secs(600), first).await.unwrap_or(Err("nopeers".into()))
    }

    pub async fn forget(&self, hash: &str) {
        self.held.lock().unwrap().remove(hash);
        if let Ok(h) = TorrentIdOrHash::parse(hash) {
            let _ = self.session.delete(h, false).await;
        }
    }

    pub async fn download(&self, w: Work<'_>, live: &Live) -> Result<(), DlError> {
        let broken = |e: anyhow::Error| DlError::Io(first_line(e));
        let id = TorrentIdOrHash::parse(w.hash).map_err(broken)?;
        let same_limit = self.held.lock().unwrap().remove(w.hash) == Some(w.limit);
        let kept = self.session.get(id).filter(|_| same_limit);
        *live.stage.lock().unwrap() = "check";
        let torrent = match kept {
            Some(t) if self.session.unpause(&t).await.is_ok() => t,
            _ => {
                self.forget(w.hash).await;
                let trackers = Magnet::parse(w.url).map(|m| m.trackers).ok();
                let options = AddTorrentOptions {
                    only_files: Some(w.picked),
                    overwrite: true,
                    output_folder: Some(String::new()),
                    ratelimits: LimitsConfig { upload_bps: None, download_bps: bps(w.limit) },
                    storage_factory: Some(DiskFactory(Arc::new(w.paths)).boxed()),
                    trackers,
                    ..Default::default()
                };
                let add = AddTorrent::from_bytes(Bytes::from(w.bytes));
                let r = self.session.add_torrent(add, Some(options)).await.map_err(broken)?;
                r.into_handle().ok_or_else(|| DlError::Io("@badtorrent".into()))?
            }
        };
        let result = loop {
            let s = torrent.stats();
            match s.state {
                TorrentStatsState::Live | TorrentStatsState::Paused => {
                    *live.stage.lock().unwrap() = "";
                    live.done.store(s.progress_bytes, Relaxed);
                    live.total.store(s.total_bytes, Relaxed);
                    if let Some(l) = &s.live {
                        live.speed.store(l.download_speed.as_bytes(), Relaxed);
                        live.up.store(l.upload_speed.as_bytes(), Relaxed);
                        live.conns.store(l.snapshot.peer_stats.live as usize, Relaxed);
                    }
                    if s.finished {
                        break Ok(());
                    }
                }
                TorrentStatsState::Error => break Err(DlError::Io(first_line(s.error.unwrap_or_default()))),
                TorrentStatsState::Initializing { .. } => {}
            }
            tokio::select! {
                _ = live.cancel.cancelled() => break Err(DlError::Cancelled),
                _ = tokio::time::sleep(Duration::from_millis(400)) => {}
            }
        };
        // A paused torrent is kept as it is, so that going on does not check every file again.
        if result == Err(DlError::Cancelled)
            && torrent.live().is_some()
            && self.session.pause(&torrent).await.is_ok()
        {
            self.held.lock().unwrap().insert(w.hash.into(), w.limit);
        } else {
            self.forget(w.hash).await;
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bencoded(files: &[&[&str]]) -> Vec<u8> {
        let s = |t: &str| format!("{}:{t}", t.len());
        let list: String = files
            .iter()
            .map(|p| format!("d6:lengthi1e4:pathl{}ee", p.iter().map(|c| s(c)).collect::<String>()))
            .collect();
        let mut v = format!("d4:infod5:filesl{list}e4:name{}12:piece lengthi16384e6:pieces20:", s("a:b")).into_bytes();
        v.extend([7u8; 20]);
        v.extend(b"ee");
        v
    }

    #[test]
    fn names_cannot_escape() {
        let (name, t) = read_file(&bencoded(&[&["C:", "evil.exe"], &["x?.txt"], &["x*.txt"], &["CON", "a."]])).unwrap();
        assert_eq!(name, "a_b");
        let got: Vec<_> = t.files.iter().map(|f| f.path.to_str().unwrap()).collect();
        assert_eq!(got, [r"C_\evil.exe", "x_.txt", "x_ (1).txt", r"_CON\a"]);
        let root = Path::new(r"D:\down\a_b");
        assert!(t.paths(root).iter().all(|p| p.starts_with(root)));
        assert!(read_file(&bencoded(&[&["..", "x"]])).is_err());
        assert!(read_file(b"<html>").is_err());
    }

    #[test]
    fn magnets() {
        let hash = "08ada5a7a6183aae1e09d831df6748d566095a10";
        let (h, n) = read_magnet(&format!("magnet:?xt=urn:btih:{hash}&dn=a%2Fb")).unwrap();
        assert_eq!((h.as_str(), n.as_deref()), (hash, Some("a_b")));
        assert!(read_magnet("magnet:?dn=x").is_err());
        assert!(is_magnet("MAGNET:?xt") && !is_magnet("http://magnet:"));
    }
}
