//! Segmented HTTP download: several connections write to one file, and a connection
//! that finishes early takes half of the largest piece still missing.
use futures_util::StreamExt;
use reqwest::header::*;
use reqwest::{Client, Response, StatusCode};
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::os::windows::fs::FileExt;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;

/// Bytes written at once. Must stay below MIN_SPLIT: a split never moves the end of a
/// segment closer than MIN_SPLIT to its position, so an in-flight write stays inside it.
const WRITE_MAX: usize = 256 * 1024;
const MIN_SPLIT: u64 = 512 * 1024;
const MAX_FAILURES: u32 = 8;

#[derive(Debug, Clone, PartialEq)]
pub enum DlError {
    Cancelled,
    /// The file on the server is no longer the one we started with.
    Changed,
    Status(u16),
    Net(String),
    Io(String),
    /// A web page came back in place of the file.
    Html,
}

impl DlError {
    /// A code that i18n turns into a sentence.
    pub fn code(&self) -> String {
        match self {
            DlError::Cancelled => "cancelled".into(),
            DlError::Changed => "changed".into(),
            DlError::Status(401 | 403) => "denied".into(),
            DlError::Status(404 | 410) => "gone".into(),
            DlError::Status(c) => format!("status:{c}"),
            DlError::Net(e) if e.starts_with('@') => e[1..].into(),
            DlError::Net(e) => format!("net:{e}"),
            DlError::Io(e) if e.starts_with('@') => e[1..].into(),
            DlError::Io(e) => format!("disk:{e}"),
            DlError::Html => "webpage".into(),
        }
    }
    fn transient(&self) -> bool {
        match self {
            DlError::Net(_) => true,
            DlError::Status(c) => *c == 408 || *c == 429 || *c >= 500,
            _ => false,
        }
    }
}

fn net(e: reqwest::Error) -> DlError {
    // The URL can hold private tokens, keep it out of messages.
    let e = e.without_url();
    let mut msg = e.to_string();
    let mut src = std::error::Error::source(&e);
    while let Some(s) = src {
        msg = s.to_string();
        src = s.source();
    }
    DlError::Net(msg)
}

fn io(e: std::io::Error) -> DlError {
    DlError::Io(e.to_string())
}

#[derive(Debug, Clone, Default)]
pub struct Request {
    pub url: String,
    pub referer: String,
    pub user_agent: String,
    pub cookies: String,
}

#[derive(Debug, Clone, Default)]
pub struct Meta {
    pub final_url: String,
    pub name: Option<String>,
    pub size: Option<u64>,
    pub resumable: bool,
    pub etag: Option<String>,
    pub mime: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Seg {
    pub start: u64,
    pub pos: u64,
    /// Exclusive. u64::MAX when the server does not say how long the file is.
    pub end: u64,
    #[serde(skip)]
    pub active: bool,
    /// What the connection is doing, for the details window.
    #[serde(skip)]
    pub state: &'static str,
}

/// State shared between a running download and whoever watches it.
#[derive(Default)]
pub struct Live {
    pub cancel: CancellationToken,
    pub segs: Mutex<Vec<Seg>>,
    pub file: Mutex<Option<Arc<File>>>,
    pub conns: AtomicUsize,
    /// Bytes per second; the core computes it for files, yt-dlp reports it for videos.
    pub speed: AtomicU64,
    /// Used by videos, where there are no segments.
    pub done: AtomicU64,
    pub total: AtomicU64,
    /// Bytes per second sent to others, torrents only.
    pub up: AtomicU64,
    pub stage: Mutex<&'static str>,
    /// Limit of this download alone, on top of the global one.
    pub limiter: Limiter,
}

impl Live {
    fn set_state(&self, i: usize, state: &'static str) {
        self.segs.lock().unwrap()[i].state = state;
    }
    pub fn downloaded(&self) -> u64 {
        let segs = self.segs.lock().unwrap();
        if segs.is_empty() {
            self.done.load(Relaxed)
        } else {
            segs.iter().map(|s| s.pos - s.start).sum()
        }
    }
}

/// Speed limit shared by every connection. 0 means no limit.
#[derive(Default)]
pub struct Limiter {
    rate: AtomicU64,
    next: tokio::sync::Mutex<Option<Instant>>,
}

impl Limiter {
    pub fn set(&self, bytes_per_sec: u64) {
        self.rate.store(bytes_per_sec, Relaxed);
    }
    async fn take(&self, n: usize) {
        let rate = self.rate.load(Relaxed);
        if rate == 0 {
            return;
        }
        let wait = {
            let mut next = self.next.lock().await;
            let now = Instant::now();
            let at = next.unwrap_or(now).max(now);
            *next = Some(at + Duration::from_secs_f64(n as f64 / rate as f64));
            at - now
        };
        // A long backlog would survive a limit change, so sleep in short steps.
        let until = Instant::now() + wait;
        while Instant::now() < until && self.rate.load(Relaxed) == rate {
            tokio::time::sleep((until - Instant::now()).min(Duration::from_millis(250))).await;
        }
        if self.rate.load(Relaxed) != rate {
            *self.next.lock().await = None;
        }
    }
}

pub const DEFAULT_UA: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/159.0.0.0 Safari/537.36";

pub fn client() -> Client {
    Client::builder()
        .connect_timeout(Duration::from_secs(20))
        .read_timeout(Duration::from_secs(40))
        // One multiplexed HTTP/2 connection would defeat the point of many connections.
        .http1_only()
        .build()
        .expect("http client")
}

fn build(client: &Client, req: &Request, url: &str) -> reqwest::RequestBuilder {
    let ua = if req.user_agent.is_empty() { DEFAULT_UA } else { &req.user_agent };
    let mut b = client.get(url).header(USER_AGENT, ua).header(ACCEPT, "*/*").header(ACCEPT_ENCODING, "identity");
    if let Ok(v) = HeaderValue::from_str(&req.referer) {
        if !v.is_empty() {
            b = b.header(REFERER, v);
        }
    }
    // Only to the original host: a final URL elsewhere must not receive these cookies.
    let same_host = reqwest::Url::parse(url).ok().and_then(|u| u.host_str().map(str::to_owned))
        == reqwest::Url::parse(&req.url).ok().and_then(|u| u.host_str().map(str::to_owned));
    if same_host && !req.cookies.is_empty() {
        if let Ok(mut v) = HeaderValue::from_bytes(req.cookies.as_bytes()) {
            v.set_sensitive(true);
            b = b.header(COOKIE, v);
        }
    }
    b
}

/// "bytes 5-9/10" -> (5, Some(10))
fn content_range(r: &Response) -> Option<(u64, Option<u64>)> {
    let v = r.headers().get(CONTENT_RANGE)?.to_str().ok()?.trim().strip_prefix("bytes")?.trim();
    let (range, total) = v.split_once('/')?;
    Some((range.split_once('-')?.0.trim().parse().ok()?, total.trim().parse().ok()))
}

/// Asks for the file and learns its name, size and whether it can be split.
/// The response is returned so it can serve as the first connection.
pub async fn probe(client: &Client, req: &Request) -> Result<(Meta, Response), DlError> {
    let mut res = build(client, req, &req.url).header(RANGE, "bytes=0-").send().await.map_err(net)?;
    if res.status() == StatusCode::RANGE_NOT_SATISFIABLE {
        res = build(client, req, &req.url).send().await.map_err(net)?;
    }
    let status = res.status();
    if !status.is_success() {
        return Err(DlError::Status(status.as_u16()));
    }
    let h = res.headers();
    let mime = h.get(CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
    let (mut size, mut resumable) = (res.content_length(), false);
    if status == StatusCode::PARTIAL_CONTENT {
        match content_range(&res) {
            Some((0, total)) => {
                size = total;
                resumable = total.is_some();
            }
            _ => return Err(DlError::Net("Content-Range".into())),
        }
    }
    let mut name = h
        .get(CONTENT_DISPOSITION)
        .and_then(|v| crate::util::name_from_disposition(v.as_bytes()))
        .or_else(|| crate::util::name_from_url(res.url()))
        .or_else(|| reqwest::Url::parse(&req.url).ok().and_then(|u| crate::util::name_from_url(&u)))
        .unwrap_or_else(|| "download".into());
    if crate::util::split_ext(&name).1.is_empty() {
        if let Some(ext) = crate::util::ext_for_mime(&mime) {
            name = format!("{name}.{ext}");
        }
    }
    let meta = Meta {
        final_url: res.url().to_string(),
        name: Some(crate::util::sanitize(&name)),
        size,
        resumable,
        etag: h.get(ETAG).and_then(|v| v.to_str().ok()).map(str::to_owned),
        mime,
    };
    Ok((meta, res))
}

pub struct Ctx {
    pub client: Client,
    pub req: Request,
    pub meta: Meta,
    pub limiter: Arc<Limiter>,
    pub max_conns: usize,
}

/// Picks the next piece to work on and marks it active.
fn claim(segs: &mut Vec<Seg>, can_split: bool) -> Option<usize> {
    if let Some(i) = segs.iter().position(|s| !s.active && s.pos < s.end) {
        segs[i].active = true;
        return Some(i);
    }
    if !can_split {
        return None;
    }
    let i = (0..segs.len()).filter(|&i| segs[i].active).max_by_key(|&i| segs[i].end - segs[i].pos)?;
    let rem = segs[i].end - segs[i].pos;
    if rem < 2 * MIN_SPLIT {
        return None;
    }
    let mid = segs[i].pos + rem / 2;
    let end = segs[i].end;
    segs[i].end = mid;
    segs.push(Seg { start: mid, pos: mid, end, active: true, state: "" });
    Some(segs.len() - 1)
}

/// Runs until every segment in `live.segs` is complete.
pub async fn download(ctx: Arc<Ctx>, live: Arc<Live>, file: Arc<File>, first: Option<Response>) -> Result<(), DlError> {
    let split = ctx.meta.resumable && ctx.meta.size.is_some();
    let mut allowed = if split { ctx.max_conns.max(1) } else { 1 };
    let mut first = first;
    let mut workers: JoinSet<(usize, Result<(), DlError>)> = JoinSet::new();
    let (mut failures, mut best) = (0u32, live.downloaded());
    loop {
        while workers.len() < allowed {
            let Some(i) = claim(&mut live.segs.lock().unwrap(), split) else { break };
            // The probe response starts at byte 0, it only fits a segment that does too.
            let response = if live.segs.lock().unwrap()[i].pos == 0 { first.take() } else { None };
            let delay = if failures == 0 { 0 } else { 500u64 << failures.min(6) };
            let (ctx, live, file) = (ctx.clone(), live.clone(), file.clone());
            workers.spawn(async move {
                if delay > 0 {
                    live.set_state(i, "wait");
                    tokio::time::sleep(Duration::from_millis(delay)).await;
                }
                live.conns.fetch_add(1, Relaxed);
                let _guard = Decrement(live.clone());
                (i, worker(&ctx, &live, &file, i, response).await)
            });
        }
        first = None;
        if workers.is_empty() {
            return Ok(());
        }
        // Dropping the JoinSet on return aborts the workers; writes never span an await.
        let joined = tokio::select! {
            _ = live.cancel.cancelled() => return Err(DlError::Cancelled),
            j = workers.join_next() => j,
        };
        let (i, result) = match joined {
            Some(Ok(r)) => r,
            Some(Err(e)) => return Err(DlError::Io(e.to_string())),
            None => return Ok(()),
        };
        live.segs.lock().unwrap()[i].active = false;
        let Err(err) = result else {
            failures = 0;
            continue;
        };
        if matches!(err, DlError::Io(_) | DlError::Changed) {
            return Err(err);
        }
        let done = live.downloaded();
        if done > best {
            best = done;
            failures = 0;
        }
        if matches!(err, DlError::Status(_)) && !workers.is_empty() {
            // Servers that cap connections refuse the extra ones; carry on with the rest.
            allowed = workers.len();
            continue;
        }
        failures += 1;
        if !err.transient() || failures > MAX_FAILURES {
            return Err(err);
        }
        if !ctx.meta.resumable {
            let mut segs = live.segs.lock().unwrap();
            segs[0].pos = 0;
            best = 0;
        }
    }
}

struct Decrement(Arc<Live>);
impl Drop for Decrement {
    fn drop(&mut self) {
        self.0.conns.fetch_sub(1, Relaxed);
    }
}

async fn worker(ctx: &Ctx, live: &Live, file: &File, i: usize, first: Option<Response>) -> Result<(), DlError> {
    let (pos, end) = {
        let s = &live.segs.lock().unwrap()[i];
        (s.pos, s.end)
    };
    if pos >= end {
        return Ok(());
    }
    let res = match first {
        Some(r) => r,
        None => {
            let mut b = build(&ctx.client, &ctx.req, &ctx.meta.final_url);
            if ctx.meta.resumable {
                b = b.header(RANGE, format!("bytes={pos}-{}", end - 1));
            }
            live.set_state(i, "connect");
            let r = b.send().await.map_err(net)?;
            match r.status() {
                StatusCode::PARTIAL_CONTENT if ctx.meta.resumable => {
                    let etag = r.headers().get(ETAG).and_then(|v| v.to_str().ok());
                    let other_etag = matches!((etag, ctx.meta.etag.as_deref()), (Some(a), Some(b)) if a != b);
                    match content_range(&r) {
                        Some((p, total)) if p == pos && (total.is_none() || total == ctx.meta.size) && !other_etag => {}
                        _ => return Err(DlError::Changed),
                    }
                }
                StatusCode::OK if !ctx.meta.resumable => {}
                s if s.is_success() || s == StatusCode::RANGE_NOT_SATISFIABLE => return Err(DlError::Changed),
                s => return Err(DlError::Status(s.as_u16())),
            }
            r
        }
    };
    live.set_state(i, "receive");
    let mut stream = res.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(net)?;
        for piece in chunk.chunks(WRITE_MAX) {
            ctx.limiter.take(piece.len()).await;
            live.limiter.take(piece.len()).await;
            // `end` can shrink while we work, when another connection takes half.
            let (pos, end) = {
                let s = &live.segs.lock().unwrap()[i];
                (s.pos, s.end)
            };
            let n = (piece.len() as u64).min(end.saturating_sub(pos)) as usize;
            let mut written = 0;
            while written < n {
                match file.seek_write(&piece[written..n], pos + written as u64) {
                    Ok(0) => return Err(DlError::Io("write returned 0".into())),
                    Ok(w) => written += w,
                    Err(e) => return Err(io(e)),
                }
            }
            let mut segs = live.segs.lock().unwrap();
            segs[i].pos = pos + n as u64;
            if segs[i].pos >= segs[i].end {
                return Ok(());
            }
        }
    }
    let mut segs = live.segs.lock().unwrap();
    if segs[i].end == u64::MAX {
        segs[i].end = segs[i].pos;
        Ok(())
    } else if segs[i].pos >= segs[i].end {
        Ok(())
    } else {
        Err(DlError::Net("@dropped".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_takes_half_of_the_largest() {
        let mut s = vec![Seg { start: 0, pos: 0, end: 8 << 20, active: false, state: "" }];
        assert_eq!(claim(&mut s, true), Some(0));
        assert_eq!(claim(&mut s, true), Some(1));
        assert_eq!((s[0].end, s[1].start, s[1].end), (4 << 20, 4 << 20, 8 << 20));
        s[0].pos = s[0].end - 10;
        s[1].pos = s[1].end - 10;
        assert_eq!(claim(&mut s, true), None);
    }
}
