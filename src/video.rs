//! Streaming sites and HLS/DASH playlists, through yt-dlp and ffmpeg.
use crate::engine::{DlError, Live};
use crate::win::Job;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio::process::{Child, Command};

/// Looks next to the application first, then in PATH.
pub fn find_tool(name: &str) -> Option<PathBuf> {
    let file = format!("{name}.exe");
    let own = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf));
    let path = std::env::var_os("PATH").unwrap_or_default();
    own.into_iter()
        .chain(std::env::split_paths(&path))
        .chain(dirs::home_dir().map(|h| h.join(".local").join("bin")))
        .map(|d| d.join(&file))
        .find(|p| p.is_file())
}

pub struct Source<'a> {
    pub url: &'a str,
    pub referer: &'a str,
    pub user_agent: &'a str,
    /// Netscape cookie file, or empty.
    pub cookies: &'a str,
}

fn command(src: &Source, cookie_file: Option<&Path>) -> Result<Command, String> {
    let exe = find_tool("yt-dlp").ok_or("noytdlp")?;
    if !crate::util::is_http(src.url) {
        return Err("badurl".into());
    }
    let mut c = Command::new(exe);
    c.args(["--ignore-config", "--no-playlist", "--no-warnings", "--encoding", "utf-8"]);
    if find_tool("node").is_some() {
        c.args(["--js-runtimes", "node"]);
    }
    if let Some(ff) = find_tool("ffmpeg") {
        c.arg("--ffmpeg-location").arg(ff);
    }
    if !src.referer.is_empty() {
        c.arg(format!("--referer={}", src.referer));
    }
    if is_manifest(src.url) && !src.user_agent.is_empty() {
        c.arg(format!("--user-agent={}", src.user_agent));
    }
    if let Some(f) = cookie_file {
        c.arg("--cookies").arg(f);
    }
    c.env("PYTHONUTF8", "1").env("PYTHONIOENCODING", "utf-8");
    c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    c.kill_on_drop(true);
    Ok(c)
}

pub fn is_manifest(url: &str) -> bool {
    reqwest::Url::parse(url).is_ok_and(|u| {
        let p = u.path().to_ascii_lowercase();
        p.ends_with(".m3u8") || p.ends_with(".mpd")
    })
}

fn spawn(mut c: Command) -> Result<(Child, Option<Job>), String> {
    let child = c.spawn().map_err(|e| format!("raw:yt-dlp: {e}"))?;
    let job = child.raw_handle().and_then(|h| Job::holding(h as _));
    Ok((child, job))
}

/// Cookies live on disk only while yt-dlp runs.
struct CookieFile(PathBuf);
impl CookieFile {
    fn new(dir: &Path, text: &str) -> Option<Self> {
        let mut id = [0u8; 8];
        getrandom::fill(&mut id).ok()?;
        let p = dir.join(format!("ck-{:016x}.txt", u64::from_le_bytes(id)));
        std::fs::write(&p, text).ok()?;
        Some(Self(p))
    }
}
impl Drop for CookieFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn clean_error(stderr: &str) -> String {
    let line = stderr
        .lines()
        .rev()
        .find_map(|l| l.trim().strip_prefix("ERROR:"))
        .or_else(|| stderr.lines().rev().find(|l| !l.trim().is_empty()))
        .unwrap_or("yt-dlp")
        .trim();
    let line = line.split("; please report").next().unwrap_or(line);
    if line.contains("Unsupported URL") {
        return "novideo".into();
    }
    if line.contains("DRM") {
        return "drm".into();
    }
    format!("raw:{}", line.chars().take(300).collect::<String>())
}

/// Lists the qualities available. Signed-in cookies are only used when the site refuses without them.
pub async fn formats(src: &Source<'_>, tmp: &Path) -> Result<Value, String> {
    static RECENT: Mutex<Vec<(String, Instant, Value)>> = Mutex::new(Vec::new());
    {
        let mut recent = RECENT.lock().unwrap();
        recent.retain(|(_, at, _)| at.elapsed() < Duration::from_secs(600));
        if let Some((_, _, v)) = recent.iter().find(|(u, _, _)| u == src.url) {
            return Ok(v.clone());
        }
    }
    let found = match hedged(src).await {
        // Being signed in changes nothing when there is no video or the site does not answer.
        Err(e) if !src.cookies.is_empty() && e != "novideo" && e != "slowsite" => {
            let file = CookieFile::new(tmp, src.cookies);
            formats_once(src, file.as_ref().map(|f| f.0.as_path())).await
        }
        r => r,
    }?;
    let mut recent = RECENT.lock().unwrap();
    if recent.len() >= 50 {
        recent.remove(0);
    }
    recent.push((src.url.to_string(), Instant::now(), found.clone()));
    Ok(found)
}

/// One stuck connection can hold a site's answer for many seconds while a new one gets it at once,
/// so a slow first try is joined by a second and the first good answer wins.
async fn hedged(src: &Source<'_>) -> Result<Value, String> {
    let first = formats_once(src, None);
    tokio::pin!(first);
    if let Ok(r) = tokio::time::timeout(Duration::from_secs(8), &mut first).await {
        return r;
    }
    let second = formats_once(src, None);
    tokio::pin!(second);
    tokio::select! {
        r = &mut first => if r.is_ok() { r } else { second.await },
        r = &mut second => if r.is_ok() { r } else { first.await },
    }
}

async fn formats_once(src: &Source<'_>, cookies: Option<&Path>) -> Result<Value, String> {
    let mut c = command(src, cookies)?;
    c.args(["--socket-timeout", "10", "-J", "--", src.url]);
    let (child, _job) = spawn(c)?;
    let out = tokio::time::timeout(Duration::from_secs(40), child.wait_with_output())
        .await
        .map_err(|_| "slowsite".to_string())?
        .map_err(|e| format!("raw:{e}"))?;
    if !out.status.success() {
        return Err(clean_error(&String::from_utf8_lossy(&out.stderr)));
    }
    let info: Value = serde_json::from_slice(&out.stdout).map_err(|e| format!("raw:{e}"))?;
    summarize(&info).ok_or_else(|| "novideo".into())
}

fn summarize(info: &Value) -> Option<Value> {
    // Some pages come back as a one-video playlist.
    let info = match info["entries"].as_array() {
        Some(e) => e.iter().find(|v| v.is_object())?,
        None => info,
    };
    let formats = info["formats"].as_array()?;
    let has = |f: &Value, k: &str| f[k].as_str().is_some_and(|c| c != "none");
    let size = |f: &Value| f["filesize"].as_u64().or_else(|| f["filesize_approx"].as_f64().map(|v| v as u64));
    let audio = formats
        .iter()
        .filter(|f| has(f, "acodec") && !has(f, "vcodec"))
        .max_by_key(|f| f["abr"].as_f64().unwrap_or(0.0) as u64);
    let audio_size = audio.and_then(size);
    let mut best: std::collections::BTreeMap<u64, Option<u64>> = Default::default();
    for f in formats {
        // vcodec is often missing on HLS variants, the height is what identifies a video there.
        let (Some(h), false) = (f["height"].as_u64(), f["vcodec"] == "none") else { continue };
        let s = size(f).map(|s| s + if has(f, "acodec") { 0 } else { audio_size.unwrap_or(0) });
        let slot = best.entry(h).or_default();
        *slot = (*slot).max(s);
    }
    let options: Vec<Value> = best.iter().rev().map(|(h, s)| json!({"height": h, "size": s})).collect();
    if formats.is_empty() {
        return None;
    }
    Some(json!({
        "title": info["title"].as_str().unwrap_or("video"),
        "duration": info["duration"],
        "live": info["is_live"].as_bool().unwrap_or(false),
        "options": options,
        "audio_size": audio_size,
        "has_audio": formats.iter().any(|f| f["acodec"] != "none"),
    }))
}

/// These messages are already codes; the mark keeps them from being wrapped again.
fn coded(code: String) -> DlError {
    DlError::Net(format!("@{code}"))
}

pub struct Target<'a> {
    pub dir: &'a Path,
    /// Full file name, extension included.
    pub name: &'a str,
    pub tmp: &'a Path,
    /// None picks the best; ignored for audio.
    pub height: Option<u32>,
    pub audio: bool,
    pub limit: u64,
}

pub async fn download(src: &Source<'_>, t: &Target<'_>, live: &Live) -> Result<PathBuf, DlError> {
    match download_once(src, t, live, None).await {
        Err(DlError::Net(_)) if !src.cookies.is_empty() => {
            let file = CookieFile::new(t.tmp, src.cookies);
            download_once(src, t, live, file.as_ref().map(|f| f.0.as_path())).await
        }
        r => r,
    }
}

async fn download_once(
    src: &Source<'_>,
    t: &Target<'_>,
    live: &Live,
    cookies: Option<&Path>,
) -> Result<PathBuf, DlError> {
    let mut c = command(src, cookies).map_err(coded)?;
    c.args(["--socket-timeout", "20"]);
    let ffmpeg = find_tool("ffmpeg").is_some();
    let cap = t.height.map(|h| format!("[height<={h}]")).unwrap_or_default();
    if t.audio {
        c.args(["-f", "ba/b"]);
        if ffmpeg {
            c.args(["-x", "--audio-format", "mp3", "--audio-quality", "0"]);
        }
    } else if ffmpeg {
        c.arg("-f").arg(format!("bv*{cap}+ba/b{cap}/bv*+ba/b"));
        c.args(["-S", "res,vcodec:h264,acodec:aac", "--merge-output-format", "mp4", "--remux-video", "mp4"]);
    } else {
        c.arg("-f").arg(format!("b{cap}/b"));
    }
    if t.limit > 0 {
        c.arg("--limit-rate").arg(t.limit.to_string());
    }
    let stem = crate::util::split_ext(t.name).0.replace('%', "%%");
    c.arg("-P").arg(format!("home:{}", t.dir.display()));
    c.arg("-P").arg(format!("temp:{}", t.tmp.display()));
    c.arg("-o").arg(format!("{stem}.%(ext)s"));
    c.args(["-N", "8", "--retries", "10", "--fragment-retries", "10", "--no-mtime"]);
    c.args(["--newline", "--progress", "--no-simulate"]);
    c.args(["--progress-template", "download:DZP|%(progress.downloaded_bytes)s|%(progress.total_bytes)s|%(progress.total_bytes_estimate)s|%(progress.speed)s"]);
    c.args(["--progress-template", "postprocess:DZX"]);
    c.args(["--print", "after_move:DZF|%(filepath)s", "--", src.url]);

    let (mut child, _job) = spawn(c).map_err(coded)?;
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let mut stderr = child.stderr.take().unwrap();
    let errors = tokio::spawn(async move {
        let mut buf = Vec::new();
        let _ = stderr.read_to_end(&mut buf).await;
        String::from_utf8_lossy(&buf).into_owned()
    });
    *live.stage.lock().unwrap() = "";
    let expected = live.total.load(Relaxed);
    let (mut base, mut last, mut out) = (0u64, 0u64, None);
    loop {
        let line = tokio::select! {
            _ = live.cancel.cancelled() => return Err(DlError::Cancelled),
            l = lines.next_line() => l,
        };
        let Ok(Some(line)) = line else { break };
        if let Some(p) = line.trim().strip_prefix("DZP|") {
            let v: Vec<Option<f64>> = p.split('|').map(|x| x.trim().parse().ok()).collect();
            let done = v.first().copied().flatten().unwrap_or(0.0) as u64;
            // The sound comes as a second file after the picture: keep one running total.
            if done < last / 2 {
                base += last;
            }
            last = done;
            let total = v.get(1).copied().flatten().or(v.get(2).copied().flatten()).unwrap_or(0.0) as u64;
            live.done.store(base + done, Relaxed);
            if total > 0 {
                live.total.store(expected.max(base + total), Relaxed);
            }
            live.speed.store(v.get(3).copied().flatten().unwrap_or(0.0) as u64, Relaxed);
        } else if line.contains("DZX") {
            live.speed.store(0, Relaxed);
            *live.stage.lock().unwrap() = "merge";
        } else if let Some(p) = line.trim().strip_prefix("DZF|") {
            out = Some(PathBuf::from(p));
        }
    }
    let status = child.wait().await.map_err(|e| DlError::Io(e.to_string()))?;
    let errors = errors.await.unwrap_or_default();
    match out {
        Some(p) if status.success() && p.is_file() => Ok(p),
        _ => Err(coded(clean_error(&errors))),
    }
}
