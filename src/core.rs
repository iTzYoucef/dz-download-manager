//! The download list: what is queued, running and finished, and the commands that change it.
use crate::engine::{self, Ctx, DlError, Limiter, Live, Meta, Request, Seg};
use crate::{i18n, torrent, util, video, win};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    /// Waiting for the user to confirm it in the window.
    #[default]
    Pending,
    Queued,
    Running,
    Paused,
    Done,
    Error,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct VideoReq {
    pub height: Option<u32>,
    pub audio: bool,
}

/// "Options on completion" of one download.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct OnDone {
    pub open: bool,
    pub exit: bool,
    pub shutdown: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Item {
    pub id: u64,
    pub url: String,
    pub referer: String,
    pub user_agent: String,
    #[serde(with = "win::secret")]
    pub cookies: String,
    /// Empty until the server tells us.
    pub name: String,
    pub dir: PathBuf,
    pub part: Option<PathBuf>,
    pub mime: String,
    pub size: Option<u64>,
    pub downloaded: u64,
    pub segs: Vec<Seg>,
    pub etag: Option<String>,
    pub resumable: Option<bool>,
    pub status: Status,
    pub error: String,
    pub added: u64,
    pub finished: u64,
    pub tried: u64,
    /// KB/s for this download, 0 = no limit.
    pub limit_kb: u64,
    pub on_done: OnDone,
    pub video: Option<VideoReq>,
    pub torrent: Option<torrent::Torrent>,
}

impl Item {
    fn path(&self) -> PathBuf {
        self.dir.join(&self.name)
    }
    fn request(&self) -> Request {
        Request {
            url: self.url.clone(),
            referer: self.referer.clone(),
            user_agent: self.user_agent.clone(),
            cookies: self.cookies.clone(),
        }
    }
    fn tmp_dir(&self) -> PathBuf {
        self.dir.join(format!(".dzdm-{}", self.id))
    }
    fn reset(&mut self) {
        self.segs.clear();
        self.downloaded = 0;
        self.etag = None;
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub dir: PathBuf,
    pub by_category: bool,
    pub connections: usize,
    pub parallel: usize,
    /// KB/s, 0 = no limit.
    pub limit_kb: u64,
    pub ask: bool,
    pub autostart: bool,
    /// "en" or "ar".
    pub lang: String,
    /// "system", "light" or "dark".
    pub theme: String,
    /// Moving water and refraction.
    pub effects: bool,
    pub sched: bool,
    /// "HH:MM"; an empty stop means it runs until everything is finished.
    pub sched_start: String,
    pub sched_stop: String,
    /// KB/s sent to others while a torrent downloads, 0 = no limit.
    pub upload_kb: u64,
    /// The "make default" banner was answered.
    pub default_asked: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            dir: dirs::download_dir().unwrap_or_else(|| PathBuf::from("C:\\")),
            by_category: true,
            connections: 8,
            parallel: 3,
            limit_kb: 0,
            ask: true,
            autostart: false,
            lang: "en".into(),
            theme: "system".into(),
            effects: true,
            sched: false,
            sched_start: "01:00".into(),
            sched_stop: "07:00".into(),
            // A full upload line slows the download itself on ADSL.
            upload_kb: 100,
            default_asked: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum UiEvent {
    Show,
    /// A download finished or failed.
    Attention,
    /// Language or theme changed.
    Look,
    Quit,
    Minimize,
    Maximize,
    Close,
    Drag,
    Resize(u8),
}

/// "07:30" -> 450
fn minute(t: &str) -> Option<u32> {
    let (h, m) = t.split_once(':')?;
    let (h, m): (u32, u32) = (h.parse().ok()?, m.parse().ok()?);
    (h < 24 && m < 60).then_some(h * 60 + m)
}

type Notify = Box<dyn Fn(UiEvent) + Send + Sync>;

pub struct Core {
    data: PathBuf,
    items: Mutex<Vec<Item>>,
    settings: Mutex<Settings>,
    live: Mutex<HashMap<u64, Arc<Live>>>,
    client: reqwest::Client,
    limiter: Arc<Limiter>,
    notify: Notify,
    dirty: AtomicBool,
    save_lock: Mutex<()>,
    /// What to do once nothing is left to download.
    after: Mutex<OnDone>,
    powering_off: AtomicBool,
    last_minute: AtomicU32,
    /// Started by the first torrent.
    torrents: tokio::sync::OnceCell<torrent::Engine>,
    /// A problem to show once in the window.
    notice: Mutex<Option<String>>,
}

fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or("")
}

impl Core {
    /// Must be called inside a tokio runtime.
    pub fn new(data: PathBuf, notify: Notify) -> Arc<Self> {
        let read = |f: &str| std::fs::read(data.join(f)).ok();
        let settings: Settings =
            read("settings.json").and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let mut items: Vec<Item> = match read("downloads.json").map(|b| serde_json::from_slice(&b)) {
            Some(Ok(v)) => v,
            Some(Err(_)) => {
                // Keep the unreadable list instead of overwriting it.
                let _ = std::fs::rename(data.join("downloads.json"), data.join("downloads.broken.json"));
                vec![]
            }
            None => vec![],
        };
        for i in &mut items {
            if matches!(i.status, Status::Running | Status::Queued) {
                i.status = Status::Paused;
            }
        }
        let _ = std::fs::create_dir_all(data.join("torrents"));
        let limiter = Arc::new(Limiter::default());
        limiter.set(settings.limit_kb * 1024);
        let core = Arc::new(Self {
            data,
            items: Mutex::new(items),
            settings: Mutex::new(settings),
            live: Default::default(),
            client: engine::client(),
            limiter,
            notify,
            dirty: AtomicBool::new(false),
            save_lock: Mutex::new(()),
            after: Default::default(),
            powering_off: AtomicBool::new(false),
            last_minute: AtomicU32::new(win::local_minute()),
            torrents: Default::default(),
            notice: Default::default(),
        });
        tokio::spawn(core.clone().ticker());
        core
    }

    /// Measures speed, mirrors progress into the list and saves it every few seconds.
    async fn ticker(self: Arc<Self>) {
        let mut last: HashMap<u64, (u64, Instant, f64)> = HashMap::new();
        for tick in 1u64.. {
            tokio::time::sleep(Duration::from_millis(500)).await;
            self.schedule(win::local_minute());
            self.share_limit();
            let live: Vec<_> = self.live.lock().unwrap().iter().map(|(k, v)| (*k, v.clone())).collect();
            last.retain(|k, _| live.iter().any(|(id, _)| id == k));
            for (id, l) in &live {
                if l.segs.lock().unwrap().is_empty() {
                    continue;
                }
                let (now, done) = (Instant::now(), l.downloaded());
                let (prev, at, avg) = *last.get(id).unwrap_or(&(done, now, 0.0));
                let dt = now.duration_since(at).as_secs_f64();
                let speed = if dt > 0.0 { done.saturating_sub(prev) as f64 / dt } else { 0.0 };
                let avg = if avg == 0.0 { speed } else { avg * 0.7 + speed * 0.3 };
                last.insert(*id, (done, now, avg));
                l.speed.store(avg as u64, Relaxed);
            }
            let periodic = tick % 8 == 0 && !live.is_empty();
            if periodic || self.dirty.swap(false, Relaxed) {
                let core = self.clone();
                let _ = tokio::task::spawn_blocking(move || {
                    for (id, l) in &live {
                        core.checkpoint(*id, l);
                    }
                    core.save();
                })
                .await;
            }
        }
    }

    /// Torrents have a limiter of their own, so the limit is divided between them and the files.
    fn share_limit(&self) {
        let s = self.settings();
        let ids: Vec<u64> = self.live.lock().unwrap().keys().copied().collect();
        let (mut files, mut torrents) = (0, 0);
        for i in self.items.lock().unwrap().iter().filter(|i| ids.contains(&i.id) && i.video.is_none()) {
            *(if i.torrent.is_some() { &mut torrents } else { &mut files }) += 1;
        }
        let total = s.limit_kb * 1024;
        let part = |n: u64| if files + torrents == 0 { total } else { total * n / (files + torrents) };
        // A share of nothing would read as "no limit".
        self.limiter.set(part(files).max(total.min(1024)));
        if let Some(t) = self.torrents.get() {
            t.limit(part(torrents), s.upload_kb * 1024);
        }
    }

    /// Starts and stops the queue when the clock reaches the chosen minutes.
    fn schedule(self: &Arc<Self>, now: u32) {
        if self.last_minute.swap(now, Relaxed) == now {
            return;
        }
        let s = self.settings();
        if s.sched && minute(&s.sched_start) == Some(now) {
            self.all(true);
        } else if s.sched && minute(&s.sched_stop) == Some(now) {
            self.all(false);
        }
    }

    fn all(self: &Arc<Self>, start: bool) {
        let ids: Vec<u64> = self.items.lock().unwrap().iter().map(|i| i.id).collect();
        for id in ids {
            if start {
                self.requeue(id);
            } else {
                self.stop(id, Status::Paused);
            }
        }
        self.pump();
    }

    fn requeue(&self, id: u64) {
        self.edit(id, |i| {
            if matches!(i.status, Status::Paused | Status::Error) {
                i.status = Status::Queued;
            }
        });
    }

    /// Exit or power off, once the last download is through.
    fn finish_up(&self) {
        let busy = !self.live.lock().unwrap().is_empty()
            || self.items.lock().unwrap().iter().any(|i| matches!(i.status, Status::Queued | Status::Running));
        if busy {
            return;
        }
        let after = std::mem::take(&mut *self.after.lock().unwrap());
        if after.shutdown {
            self.powering_off.store(true, Relaxed);
            win::power_off(true);
            (self.notify)(UiEvent::Show);
        } else if after.exit {
            (self.notify)(UiEvent::Quit);
        }
    }

    /// Flushes the data before recording how far it got, so the record never runs ahead.
    fn checkpoint(&self, id: u64, l: &Live) {
        let segs = l.segs.lock().unwrap().clone();
        let file = l.file.lock().unwrap().clone();
        if let Some(f) = file {
            if f.sync_data().is_err() {
                return;
            }
        }
        self.edit(id, |i| {
            i.downloaded = l.downloaded();
            if !segs.is_empty() && i.video.is_none() {
                i.downloaded = segs.iter().map(|s| s.pos - s.start).sum();
                i.segs = segs;
            }
        });
    }

    fn save(&self) {
        let _guard = self.save_lock.lock().unwrap();
        let items = self.items.lock().unwrap().clone();
        if let Ok(b) = serde_json::to_vec(&items) {
            let _ = util::write_atomic(&self.data.join("downloads.json"), &b);
        }
    }

    fn edit<R>(&self, id: u64, f: impl FnOnce(&mut Item) -> R) -> Option<R> {
        self.items.lock().unwrap().iter_mut().find(|i| i.id == id).map(f)
    }

    fn get(&self, id: u64) -> Option<Item> {
        self.items.lock().unwrap().iter().find(|i| i.id == id).cloned()
    }

    pub fn settings(&self) -> Settings {
        self.settings.lock().unwrap().clone()
    }

    /// Stops everything and records the final positions.
    pub fn shutdown(&self) {
        let live: Vec<_> = self.live.lock().unwrap().iter().map(|(k, v)| (*k, v.clone())).collect();
        for (id, l) in live {
            l.cancel.cancel();
            self.checkpoint(id, &l);
        }
        self.save();
    }

    fn folder_for(&self, name: &str) -> PathBuf {
        let s = self.settings();
        if s.by_category {
            s.dir.join(util::category_folder(util::category(name)))
        } else {
            s.dir
        }
    }

    /// A file name nobody else in the list or on disk is using.
    fn free_name(&self, id: u64, dir: &Path, name: &str) -> String {
        let used: Vec<PathBuf> = self
            .items
            .lock()
            .unwrap()
            .iter()
            .filter(|i| i.id != id && i.status != Status::Done && !i.name.is_empty())
            .map(Item::path)
            .collect();
        util::unique_name(dir, name, |p| used.iter().any(|u| u == p))
    }

    /// Starts queued downloads while there is room.
    fn pump(self: &Arc<Self>) {
        self.dirty.store(true, Relaxed);
        let max = self.settings().parallel.max(1);
        let mut live = self.live.lock().unwrap();
        let mut items = self.items.lock().unwrap();
        for i in items.iter_mut() {
            if live.len() >= max {
                break;
            }
            if i.status == Status::Queued && !live.contains_key(&i.id) {
                i.status = Status::Running;
                i.error.clear();
                i.tried = util::now();
                let l = Arc::new(Live::default());
                l.limiter.set(i.limit_kb * 1024);
                live.insert(i.id, l.clone());
                let (core, id) = (self.clone(), i.id);
                tokio::spawn(async move { core.run(id, l).await });
            }
        }
    }

    async fn run(self: Arc<Self>, id: u64, live: Arc<Live>) {
        let item = self.get(id).unwrap_or_default();
        let result = if item.video.is_some() {
            self.run_video(id, &live).await
        } else if item.torrent.is_some() {
            self.run_torrent(id, &live).await
        } else {
            let mut tries = 0;
            loop {
                let before = self.get(id).map_or(0, |i| i.downloaded);
                let r = tokio::select! {
                    _ = live.cancel.cancelled() => Err(DlError::Cancelled),
                    r = self.run_file(id, &live) => r,
                };
                // Cancelling can drop run_file before it records its positions.
                if !live.segs.lock().unwrap().is_empty() {
                    self.checkpoint(id, &live);
                }
                *live.file.lock().unwrap() = None;
                let moved = live.downloaded() > before;
                tries += 1;
                match r {
                    Err(DlError::Changed) if tries < 3 => {
                        live.segs.lock().unwrap().clear();
                        self.edit(id, Item::reset);
                    }
                    // A signed link can expire half way; asking the original URL again renews it.
                    Err(DlError::Status(_)) if moved && tries < 5 => {}
                    r => break r,
                }
            }
        };
        if item.video.is_some() || item.torrent.is_some() {
            self.checkpoint(id, &live);
        }
        self.edit(id, |i| match &result {
            Ok(()) => {
                i.status = Status::Done;
                i.finished = util::now();
                i.downloaded = i.size.unwrap_or(i.downloaded);
                i.segs.clear();
                i.part = None;
                i.cookies.clear();
            }
            // Whoever cancelled already chose the new status.
            Err(DlError::Cancelled) => {}
            Err(e) => {
                i.status = Status::Error;
                i.error = e.code();
            }
        });
        self.live.lock().unwrap().remove(&id);
        if !matches!(result, Err(DlError::Cancelled)) {
            // Recorded at once: a crash right now must not make a finished file look unfinished.
            let core = self.clone();
            let _ = tokio::task::spawn_blocking(move || core.save()).await;
            (self.notify)(UiEvent::Attention);
        }
        if let (Ok(()), Some(i)) = (&result, self.get(id)) {
            if i.on_done.open {
                win::shell_open(&i.path());
            }
            let mut after = self.after.lock().unwrap();
            after.exit |= i.on_done.exit;
            after.shutdown |= i.on_done.shutdown;
        }
        self.pump();
        self.finish_up();
    }

    async fn run_file(&self, id: u64, live: &Arc<Live>) -> Result<(), DlError> {
        let item = self.get(id).ok_or(DlError::Cancelled)?;
        let (meta, response) = probe_retry(&self.client, &item.request()).await?;
        let wanted_page = item.mime.starts_with("text/html") || util::split_ext(&item.name).1.starts_with(".htm");
        if meta.mime.starts_with("text/html") && !item.name.is_empty() && !wanted_page {
            return Err(DlError::Html);
        }
        let same = item.size == meta.size && (item.etag.is_none() || meta.etag.is_none() || item.etag == meta.etag);
        let part = item.part.clone().filter(|p| p.is_file());
        let resume = meta.resumable && same && part.is_some() && !item.segs.is_empty();

        std::fs::create_dir_all(&item.dir).map_err(|e| DlError::Io(e.to_string()))?;
        let name = if item.name.is_empty() { meta.name.clone().unwrap_or_default() } else { item.name.clone() };
        let name = self.free_name(id, &item.dir, &name);
        let part = part.unwrap_or_else(|| item.dir.join(format!("{name}.{id}.dzpart")));
        if let (Some(size), Some(free)) = (meta.size, win::free_space(&item.dir)) {
            let have = if resume { item.downloaded } else { 0 };
            if size.saturating_sub(have) > free {
                return Err(DlError::Io("@nospace".into()));
            }
        }
        let segs = if resume {
            item.segs.clone()
        } else {
            vec![Seg { start: 0, pos: 0, end: meta.size.unwrap_or(u64::MAX), active: false, state: "" }]
        };
        self.edit(id, |i| {
            i.name = name.clone();
            i.part = Some(part.clone());
            i.size = meta.size;
            i.etag = meta.etag.clone();
            i.mime = meta.mime.clone();
            i.resumable = Some(meta.resumable);
            i.segs = segs.clone();
        });
        self.dirty.store(true, Relaxed);

        let file = std::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(!resume)
            .open(&part)
            .map_err(|e| DlError::Io(e.to_string()))?;
        if let Some(size) = meta.size {
            win::set_sparse(&file);
            file.set_len(size).map_err(|e| DlError::Io(e.to_string()))?;
        }
        let file = Arc::new(file);
        *live.segs.lock().unwrap() = segs;
        *live.file.lock().unwrap() = Some(file.clone());

        let ctx = Arc::new(Ctx {
            client: self.client.clone(),
            req: item.request(),
            meta: meta.clone(),
            limiter: self.limiter.clone(),
            max_conns: self.settings().connections.clamp(1, 32),
        });
        let result = engine::download(ctx, live.clone(), file.clone(), Some(response)).await;
        result?;

        let size = live.downloaded();
        if meta.size.is_some_and(|s| s != size) {
            return Err(DlError::Changed);
        }
        file.set_len(size).and_then(|_| file.sync_all()).map_err(|e| DlError::Io(e.to_string()))?;
        *live.file.lock().unwrap() = None;
        drop(file);
        // The name may have been taken while we were downloading.
        let name = self.free_name(id, &item.dir, &name);
        let dest = item.dir.join(&name);
        std::fs::rename(&part, &dest).map_err(|e| DlError::Io(e.to_string()))?;
        win::mark_from_web(&dest);
        self.edit(id, |i| {
            i.name = name;
            i.size = Some(size);
        });
        Ok(())
    }

    async fn run_video(&self, id: u64, live: &Arc<Live>) -> Result<(), DlError> {
        let item = self.get(id).ok_or(DlError::Cancelled)?;
        let req = item.video.clone().unwrap_or_default();
        let tmp = item.tmp_dir();
        std::fs::create_dir_all(&tmp).map_err(|e| DlError::Io(e.to_string()))?;
        let name = self.free_name(id, &item.dir, &item.name);
        self.edit(id, |i| i.name = name.clone());
        live.total.store(item.size.unwrap_or(0), Relaxed);
        let src = video::Source {
            url: &item.url,
            referer: &item.referer,
            user_agent: &item.user_agent,
            cookies: &item.cookies,
        };
        let target = video::Target {
            dir: &item.dir,
            name: &name,
            tmp: &tmp,
            height: req.height,
            audio: req.audio,
            limit: match (self.settings().limit_kb, item.limit_kb) {
                (0, x) | (x, 0) => x * 1024,
                (a, b) => a.min(b) * 1024,
            },
        };
        let path = video::download(&src, &target, live).await?;
        let _ = std::fs::remove_dir_all(&tmp);
        win::mark_from_web(&path);
        let size = std::fs::metadata(&path).map(|m| m.len()).ok();
        self.edit(id, |i| {
            if let Some(n) = path.file_name() {
                i.name = n.to_string_lossy().into_owned();
            }
            i.size = size;
        });
        Ok(())
    }

    async fn torrents(&self) -> Result<&torrent::Engine, String> {
        let t = self.torrents.get_or_try_init(|| torrent::Engine::start(&self.data)).await?;
        self.share_limit();
        Ok(t)
    }

    fn torrent_file(&self, id: u64) -> PathBuf {
        self.data.join("torrents").join(format!("{id}.torrent"))
    }

    /// Fills in what a .torrent file says, as long as the user has not decided otherwise.
    fn learn(&self, id: u64, bytes: &[u8]) -> Result<(), String> {
        let (name, found) = torrent::read_file(bytes)?;
        util::write_atomic(&self.torrent_file(id), bytes).map_err(|e| format!("disk:{e}"))?;
        let dir = self.folder_for(&found.biggest().map(|f| f.path.to_string_lossy().into_owned()).unwrap_or_default());
        self.edit(id, |i| {
            let Some(t) = &mut i.torrent else { return };
            if !t.files.is_empty() {
                return;
            }
            (t.files, t.single) = (found.files, found.single);
            i.size = Some(t.size());
            if !t.named {
                i.name = name;
            }
            if !t.moved {
                i.dir = dir;
            }
        });
        self.dirty.store(true, Relaxed);
        Ok(())
    }

    /// Adds a magnet link, or the contents of a .torrent file.
    fn add_torrent(self: &Arc<Self>, magnet: &str, bytes: Option<&[u8]>, ask: bool) -> Result<u64, String> {
        let (hash, name) = match bytes {
            Some(b) => torrent::read_file(b).map(|(n, t)| (t.hash, Some(n)))?,
            None => torrent::read_magnet(magnet)?,
        };
        let same = |i: &Item| i.status != Status::Done && i.torrent.as_ref().is_some_and(|t| t.hash == hash);
        if self.items.lock().unwrap().iter().any(same) {
            return Err("already".into());
        }
        // Links in private torrents carry a personal key, so this address is only the hash.
        let url = if bytes.is_some() { format!("magnet:?xt=urn:btih:{hash}") } else { magnet.trim().to_string() };
        let id = self.insert_with(
            Item {
                url,
                name: name.unwrap_or_else(|| hash.clone()),
                dir: self.folder_for(""),
                resumable: Some(true),
                torrent: Some(torrent::Torrent { hash, ..Default::default() }),
                ..Default::default()
            },
            ask,
            |id| bytes.map_or(Ok(()), |b| self.learn(id, b)),
        )?;
        if bytes.is_none() && ask {
            // The window shows the files as soon as somebody tells us what they are.
            let core = self.clone();
            tokio::spawn(async move {
                let Some(item) = core.get(id) else { return };
                let Ok(engine) = core.torrents().await else { return };
                let waiting = async {
                    while core.get(id).is_some_and(|i| i.status == Status::Pending) {
                        tokio::time::sleep(Duration::from_millis(300)).await;
                    }
                };
                tokio::select! {
                    r = engine.describe(&item.url) => if let Ok(b) = r { let _ = core.learn(id, &b); },
                    _ = waiting => {}
                }
            });
        }
        Ok(id)
    }

    /// Fetches a .torrent file from the web and adds it.
    async fn add_torrent_url(self: &Arc<Self>, req: &Request, ask: bool) -> Result<u64, String> {
        let (_, mut r) = engine::probe(&self.client, req).await.map_err(|e| e.code())?;
        let mut bytes = Vec::new();
        while let Some(c) = r.chunk().await.map_err(|e| format!("net:{}", e.without_url()))? {
            bytes.extend_from_slice(&c);
            if bytes.len() > torrent::MAX_FILE {
                return Err("badtorrent".into());
            }
        }
        self.add_torrent("", Some(&bytes), ask)
    }

    /// What Windows passes when a .torrent file or a magnet link is opened.
    /// A problem is shown in the window, there is no other place for it.
    pub async fn open_torrent(self: &Arc<Self>, req: &Value) -> Result<Value, String> {
        let name = text(req, "file");
        let result = if name.is_empty() {
            self.add_torrent(text(req, "url"), None, true)
        } else {
            // Only files that `hand_in` put there, never a path of somebody's choice.
            if !name.starts_with("in-") || name.contains(['/', '\\', ':']) {
                return Err("badtorrent".into());
            }
            let path = self.data.join("torrents").join(name);
            let bytes = std::fs::read(&path).map_err(|e| format!("disk:{e}"));
            let _ = std::fs::remove_file(&path);
            bytes.and_then(|b| self.add_torrent("", Some(&b), true))
        };
        if let Err(e) = &result {
            *self.notice.lock().unwrap() = Some(e.clone());
            (self.notify)(UiEvent::Show);
        }
        result.map(|id| json!({"id": id}))
    }

    async fn run_torrent(&self, id: u64, live: &Arc<Live>) -> Result<(), DlError> {
        let coded = |e: String| DlError::Net(format!("@{e}"));
        let item = self.get(id).ok_or(DlError::Cancelled)?;
        live.done.store(item.downloaded, Relaxed);
        let engine = self.torrents().await.map_err(coded)?;
        let file = self.torrent_file(id);
        if !file.is_file() {
            *live.stage.lock().unwrap() = "peers";
            let bytes = tokio::select! {
                _ = live.cancel.cancelled() => return Err(DlError::Cancelled),
                r = engine.describe(&item.url) => r.map_err(coded)?,
            };
            self.learn(id, &bytes).map_err(coded)?;
        }
        let bytes = std::fs::read(&file).map_err(|e| DlError::Io(e.to_string()))?;
        let mut item = self.get(id).ok_or(DlError::Cancelled)?;
        let mut t = item.torrent.clone().unwrap_or_default();
        if !t.placed {
            std::fs::create_dir_all(&item.dir).map_err(|e| DlError::Io(e.to_string()))?;
            item.name = self.free_name(id, &item.dir, &item.name);
            t.placed = true;
            self.edit(id, |i| {
                i.name = item.name.clone();
                i.torrent = Some(t.clone());
            });
            self.dirty.store(true, Relaxed);
        }
        if win::free_space(&item.dir).is_some_and(|free| t.size().saturating_sub(item.downloaded) > free) {
            return Err(DlError::Io("@nospace".into()));
        }
        let root = item.path();
        let picked = (0..t.files.len()).filter(|&n| t.files[n].pick).collect();
        let work = torrent::Work {
            hash: &t.hash,
            bytes,
            url: &item.url,
            paths: t.paths(&root),
            picked,
            limit: item.limit_kb * 1024,
        };
        engine.download(work, live).await?;
        for (f, p) in t.files.iter().zip(t.paths(&root)) {
            if f.pick {
                win::mark_from_web(&p);
            }
        }
        // Pieces do not end where files end, so files nobody asked for can have a few bytes.
        let _ = t.erase(&root, |f| !f.pick);
        let _ = std::fs::remove_file(&file);
        self.edit(id, |i| i.size = Some(t.size()));
        Ok(())
    }

    fn insert(self: &Arc<Self>, item: Item, ask: bool) -> u64 {
        self.insert_with(item, ask, |_| Ok(())).unwrap_or_default()
    }

    /// `prepare` runs before the download can start or be shown.
    fn insert_with(
        self: &Arc<Self>,
        mut item: Item,
        ask: bool,
        prepare: impl FnOnce(u64) -> Result<(), String>,
    ) -> Result<u64, String> {
        let status = if ask { Status::Pending } else { Status::Queued };
        {
            let mut items = self.items.lock().unwrap();
            item.id = items.iter().map(|i| i.id).max().unwrap_or(0).max(util::now()) + 1;
            item.added = util::now();
            item.status = Status::Paused;
            items.push(item.clone());
        }
        if let Err(e) = prepare(item.id) {
            self.items.lock().unwrap().retain(|i| i.id != item.id);
            return Err(e);
        }
        self.edit(item.id, |i| i.status = status);
        if ask {
            (self.notify)(UiEvent::Show);
        }
        self.pump();
        Ok(item.id)
    }

    fn stop(&self, id: u64, status: Status) {
        self.edit(id, |i| {
            if matches!(i.status, Status::Running | Status::Queued) {
                i.status = status;
            }
        });
        if let Some(l) = self.live.lock().unwrap().get(&id) {
            l.cancel.cancel();
        }
    }

    /// True once the download's task has let go of its files.
    async fn wait_stopped(&self, id: u64) -> bool {
        for _ in 0..100 {
            if !self.live.lock().unwrap().contains_key(&id) {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        false
    }

    fn list(&self) -> Value {
        let lang = self.settings().lang;
        let live = self.live.lock().unwrap().clone();
        let items = self.items.lock().unwrap();
        let rows: Vec<Value> = items
            .iter()
            .map(|i| {
                let l = live.get(&i.id).filter(|_| i.status == Status::Running);
                let (mut done, mut size, mut segs) = (i.downloaded, i.size, i.segs.clone());
                if let Some(l) = l {
                    let now = l.segs.lock().unwrap().clone();
                    if !now.is_empty() {
                        segs = now;
                    }
                    done = l.downloaded().max(if segs.is_empty() { i.downloaded } else { 0 });
                    size = size.max(Some(l.total.load(Relaxed)).filter(|t| *t > 0));
                }
                let known = size.unwrap_or(0) as f64;
                let bars: Vec<[f64; 3]> = if known > 0.0 {
                    segs.iter().map(|s| [s.start, s.pos, s.end].map(|v| v as f64 / known)).collect()
                } else {
                    vec![]
                };
                let conns: Vec<Value> = segs
                    .iter()
                    .filter(|s| s.active)
                    .map(|s| json!([s.pos - s.start, s.state]))
                    .collect();
                json!({
                    "conn": conns, "tried": i.tried, "limit_kb": i.limit_kb, "on_done": i.on_done,
                    "id": i.id, "name": i.name, "url": i.url, "dir": i.dir, "size": size, "downloaded": done,
                    "status": i.status, "error": i18n::text(&i.error, &lang), "resumable": i.resumable, "added": i.added,
                    "torrent": i.torrent.is_some(), "files_known": i.torrent.as_ref().is_none_or(|t| !t.files.is_empty()),
                    "up": l.map_or(0, |l| l.up.load(Relaxed)),
                    "category": if i.torrent.is_some() {
                        "torrent"
                    } else if i.name.is_empty() {
                        let url = reqwest::Url::parse(&i.url).ok();
                        util::category(&url.and_then(|u| util::name_from_url(&u)).unwrap_or_default())
                    } else {
                        util::category(&i.name)
                    },
                    "video": i.video.is_some(), "segs": bars,
                    "speed": l.map_or(0, |l| l.speed.load(Relaxed)),
                    "conns": l.map_or(0, |l| l.conns.load(Relaxed)),
                    "stage": l.map_or("", |l| *l.stage.lock().unwrap()),
                })
            })
            .collect();
        let notice = self.notice.lock().unwrap().take().map(|n| i18n::text(&n, &lang));
        json!({ "items": rows, "powering_off": self.powering_off.load(Relaxed), "notice": notice })
    }

    /// Commands the browser extension may send.
    pub async fn handle_browser(self: &Arc<Self>, req: Value) -> Value {
        let mut out = match text(&req, "cmd") {
            "ping" | "show" | "add" | "add_video" | "formats" | "add_torrent" | "open_torrent" => self.handle(req).await,
            _ => json!({"ok": false, "error": "unknown command"}),
        };
        // The extension follows the language of the app.
        out["lang"] = self.settings().lang.into();
        out
    }

    pub async fn handle(self: &Arc<Self>, req: Value) -> Value {
        match self.dispatch(&req).await {
            Ok(mut v) => {
                v["ok"] = true.into();
                v
            }
            Err(e) => json!({"ok": false, "error": i18n::text(&e, &self.settings().lang)}),
        }
    }

    async fn dispatch(self: &Arc<Self>, req: &Value) -> Result<Value, String> {
        let id = req["id"].as_u64().unwrap_or(0);
        match text(req, "cmd") {
            "ping" => Ok(json!({"app": "DzDM", "version": env!("CARGO_PKG_VERSION")})),
            "show" => {
                (self.notify)(UiEvent::Show);
                Ok(json!({}))
            }
            "list" => Ok(self.list()),
            "settings" => Ok(json!({
                "settings": self.settings(),
                "ytdlp": video::find_tool("yt-dlp").is_some(),
                "ffmpeg": video::find_tool("ffmpeg").is_some(),
                "transparency": win::transparency_on(),
                "version": env!("CARGO_PKG_VERSION"),
                "torrent_default": crate::register::is_default(),
            })),
            "settings_set" => {
                let old = self.settings();
                // Only the fields that were sent change.
                let mut merged = serde_json::to_value(&old).map_err(|e| e.to_string())?;
                for (k, v) in req["settings"].as_object().into_iter().flatten() {
                    merged[k] = v.clone();
                }
                let s: Settings = serde_json::from_value(merged).map_err(|e| format!("raw:{e}"))?;
                if !s.dir.is_absolute() {
                    return Err("badfolder".into());
                }
                if s.sched && (minute(&s.sched_start).is_none() || s.sched_start == s.sched_stop) {
                    return Err("badtime".into());
                }
                let bytes = serde_json::to_vec_pretty(&s).map_err(|e| e.to_string())?;
                util::write_atomic(&self.data.join("settings.json"), &bytes).map_err(|e| e.to_string())?;
                if s.autostart != old.autostart {
                    crate::register::set_autostart(s.autostart).map_err(|e| e.to_string())?;
                }
                let look = s.lang != old.lang || s.theme != old.theme;
                *self.settings.lock().unwrap() = s;
                self.share_limit();
                if look {
                    (self.notify)(UiEvent::Look);
                }
                self.pump();
                Ok(json!({}))
            }
            "make_default" => {
                let done = crate::register::make_default().map_err(|e| format!("raw:{e}"))?;
                if !done {
                    win::shell_open(Path::new("ms-settings:defaultapps?registeredAppUser=Dz%20Download%20Manager"));
                }
                Ok(json!({"done": done}))
            }
            "add_torrent" => {
                let ask = req["ask"].as_bool().unwrap_or(false) && (req["always"] == true || self.settings().ask);
                let url = text(req, "url");
                let id = if torrent::is_magnet(url) {
                    self.add_torrent(url, None, ask)?
                } else {
                    self.add_torrent_url(&Request { url: checked_url(req)?, ..Default::default() }, ask).await?
                };
                Ok(json!({"id": id}))
            }
            "open_torrent" => self.open_torrent(req).await,
            "pick_torrent" => {
                let filter = rfd::AsyncFileDialog::new().add_filter("Torrent", &["torrent"]);
                let Some(f) = filter.pick_file().await else { return Ok(json!({"id": null})) };
                let bytes = std::fs::read(f.path()).map_err(|e| format!("disk:{e}"))?;
                Ok(json!({"id": self.add_torrent("", Some(&bytes), true)?}))
            }
            "torrent_files" => {
                let t = self.get(id).and_then(|i| i.torrent).ok_or("missing")?;
                let rows: Vec<Value> = t.files.iter().enumerate().filter(|(_, f)| !f.pad)
                    .map(|(n, f)| json!({"n": n, "path": f.path, "len": f.len, "pick": f.pick})).collect();
                Ok(json!({"files": rows}))
            }
            "probe" => {
                if torrent::is_magnet(text(req, "url")) {
                    torrent::read_magnet(text(req, "url"))?;
                    return Ok(json!({"torrent": true}));
                }
                let url = checked_url(req)?;
                let r = Request { url, ..Default::default() };
                let (Meta { name, size, resumable, mime, .. }, _) =
                    engine::probe(&self.client, &r).await.map_err(|e| e.code())?;
                let name = name.unwrap_or_default();
                Ok(json!({
                    "torrent": torrent::looks_like_file(&name, &mime),
                    "name": name, "size": size, "resumable": resumable, "dir": self.folder_for(&name),
                    "page": mime.starts_with("text/html"),
                }))
            }
            "add" => {
                let url = checked_url(req)?;
                let name = match text(req, "name") {
                    "" => String::new(),
                    n => util::sanitize(n),
                };
                let dir = match text(req, "dir") {
                    "" => self.folder_for(&name),
                    d => absolute(d)?,
                };
                let item = Item {
                    url,
                    name,
                    dir,
                    referer: text(req, "referer").into(),
                    user_agent: text(req, "user_agent").into(),
                    cookies: text(req, "cookies").into(),
                    mime: text(req, "mime").into(),
                    size: req["size"].as_u64().filter(|s| *s > 0),
                    ..Default::default()
                };
                let ask = req["ask"].as_bool().unwrap_or(false) && self.settings().ask;
                if torrent::looks_like_file(&item.name, &item.mime) {
                    return Ok(json!({"id": self.add_torrent_url(&item.request(), ask).await?}));
                }
                Ok(json!({"id": self.insert(item, ask)}))
            }
            "formats" => {
                let url = checked_url(req)?;
                let src = video::Source {
                    url: &url,
                    referer: text(req, "referer"),
                    user_agent: text(req, "user_agent"),
                    cookies: text(req, "cookies"),
                };
                video::formats(&src, &self.data).await
            }
            "add_video" => {
                let url = checked_url(req)?;
                let audio = req["audio"].as_bool().unwrap_or(false);
                let height = req["height"].as_u64().map(|h| h as u32);
                let title = match text(req, "title") {
                    "" => "video",
                    t => t,
                };
                // Leaves room for the quality and extension within the length limit.
                let title: String = title.chars().take(120).collect();
                let name = util::sanitize(&match (audio, height) {
                    (true, _) => format!("{title}.mp3"),
                    (_, Some(h)) => format!("{title} {h}p.mp4"),
                    _ => format!("{title}.mp4"),
                });
                let item = Item {
                    url,
                    dir: self.folder_for(&name),
                    name,
                    referer: text(req, "referer").into(),
                    user_agent: text(req, "user_agent").into(),
                    cookies: text(req, "cookies").into(),
                    size: req["size"].as_u64().filter(|s| *s > 0),
                    video: Some(VideoReq { height, audio }),
                    ..Default::default()
                };
                Ok(json!({"id": self.insert(item, false)}))
            }
            // The user accepted a download sent by the browser.
            "confirm" => {
                let name = match text(req, "name") {
                    "" => None,
                    n => Some(util::sanitize(n)),
                };
                let dir = match text(req, "dir") {
                    "" => None,
                    d => Some(absolute(d)?),
                };
                let picked: Option<Vec<usize>> = serde_json::from_value(req["files"].clone()).ok();
                let empty = self.edit(id, |i| {
                    if let (Some(t), Status::Pending) = (&mut i.torrent, i.status) {
                        t.named = name.as_ref().is_some_and(|n| *n != i.name);
                        t.moved = dir.as_ref().is_some_and(|d| *d != i.dir);
                        if let (Some(p), false) = (&picked, t.files.is_empty()) {
                            if !t.files.iter().enumerate().any(|(n, f)| !f.pad && p.contains(&n)) {
                                return true;
                            }
                            for (n, f) in t.files.iter_mut().enumerate() {
                                f.pick = !f.pad && p.contains(&n);
                            }
                            i.size = Some(t.size());
                        }
                    }
                    false
                });
                if empty == Some(true) {
                    return Err("nofiles".into());
                }
                self.edit(id, |i| {
                    if i.status == Status::Pending {
                        i.name = name.unwrap_or(std::mem::take(&mut i.name));
                        i.dir = dir.unwrap_or(std::mem::take(&mut i.dir));
                        i.status = if req["later"] == true { Status::Paused } else { Status::Queued };
                    }
                });
                self.pump();
                Ok(json!({}))
            }
            "pause" => {
                self.stop(id, Status::Paused);
                self.pump();
                Ok(json!({}))
            }
            "resume" => {
                self.requeue(id);
                self.pump();
                Ok(json!({}))
            }
            "pause_all" | "resume_all" => {
                self.all(text(req, "cmd") == "resume_all");
                Ok(json!({}))
            }
            "limit" => {
                let kb = req["kb"].as_u64().unwrap_or(0);
                self.edit(id, |i| i.limit_kb = kb);
                if let Some(l) = self.live.lock().unwrap().get(&id) {
                    l.limiter.set(kb * 1024);
                }
                self.dirty.store(true, Relaxed);
                Ok(json!({}))
            }
            "on_done" => {
                let v: OnDone = serde_json::from_value(req["on_done"].clone()).map_err(|e| format!("raw:{e}"))?;
                self.edit(id, |i| i.on_done = v);
                self.dirty.store(true, Relaxed);
                Ok(json!({}))
            }
            "keep_on" => {
                self.powering_off.store(false, Relaxed);
                win::power_off(false);
                Ok(json!({}))
            }
            "window" => {
                (self.notify)(match text(req, "do") {
                    "minimize" => UiEvent::Minimize,
                    "maximize" => UiEvent::Maximize,
                    "close" => UiEvent::Close,
                    "quit" => UiEvent::Quit,
                    "drag" => UiEvent::Drag,
                    "resize" => UiEvent::Resize(req["edge"].as_u64().unwrap_or(0) as u8),
                    _ => return Err("raw:unknown".into()),
                });
                Ok(json!({}))
            }
            "delete" => {
                self.stop(id, Status::Paused);
                if !self.wait_stopped(id).await {
                    return Err("stopping".into());
                }
                let Some(item) = self.get(id) else { return Ok(json!({})) };
                if let Some(t) = &item.torrent {
                    if let Some(engine) = self.torrents.get() {
                        engine.forget(&t.hash).await;
                    }
                    // Until it has a place of its own, a file with this name is somebody else's.
                    if t.placed && (item.status != Status::Done || req["files"] == true) {
                        t.erase(&item.path(), |_| true).map_err(|e| format!("cantdelete:{e}"))?;
                    }
                    let _ = std::fs::remove_file(self.torrent_file(id));
                } else if item.status == Status::Done {
                    if req["files"] == true {
                        match std::fs::remove_file(item.path()) {
                            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                                return Err(format!("cantdelete:{e}"));
                            }
                            _ => {}
                        }
                    }
                } else {
                    if let Some(p) = &item.part {
                        let _ = std::fs::remove_file(p);
                    }
                    if item.video.is_some() {
                        let _ = std::fs::remove_dir_all(item.tmp_dir());
                    }
                }
                self.items.lock().unwrap().retain(|i| i.id != id);
                self.pump();
                Ok(json!({}))
            }
            "clear_done" => {
                self.items.lock().unwrap().retain(|i| i.status != Status::Done);
                self.pump();
                Ok(json!({}))
            }
            "open_file" | "open_folder" => {
                let item = self.get(id).ok_or("missing")?;
                let path = item.path();
                if item.status == Status::Done && !path.exists() {
                    return Err("moved".into());
                }
                match text(req, "cmd") {
                    "open_file" if item.status == Status::Done => win::shell_open(&path),
                    _ if path.exists() => win::reveal(&path),
                    _ => win::shell_open(&item.dir),
                }
                Ok(json!({}))
            }
            "pick_folder" => {
                let start = text(req, "dir").to_string();
                let picked = rfd::AsyncFileDialog::new().set_directory(start).pick_folder().await;
                Ok(json!({"dir": picked.map(|f| f.path().to_path_buf())}))
            }
            "open_extension" => {
                let dir = crate::register::extension_dir().ok_or("noextension")?;
                win::shell_open(&dir);
                Ok(json!({"dir": dir}))
            }
            _ => Err("unknown command".into()),
        }
    }
}

async fn probe_retry(client: &reqwest::Client, req: &Request) -> Result<(Meta, reqwest::Response), DlError> {
    let mut wait = 1;
    loop {
        match engine::probe(client, req).await {
            Err(DlError::Net(_) | DlError::Status(429 | 500..=599)) if wait <= 8 => {
                tokio::time::sleep(Duration::from_secs(wait)).await;
                wait *= 2;
            }
            r => return r,
        }
    }
}

fn checked_url(req: &Value) -> Result<String, String> {
    let url = text(req, "url").trim();
    if util::is_http(url) {
        Ok(url.to_string())
    } else {
        Err("badurl".into())
    }
}

fn absolute(dir: &str) -> Result<PathBuf, String> {
    let p = PathBuf::from(dir.trim());
    if p.is_absolute() {
        Ok(p)
    } else {
        Err("badfolder".into())
    }
}
