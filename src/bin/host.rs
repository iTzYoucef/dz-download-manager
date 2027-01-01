//! Native messaging host: the browser starts it, it passes one message to DzDM and exits.
use dzdm_core::{ipc, util};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::time::Duration;

const DETACHED_PROCESS: u32 = 0x8;
const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;

fn main() {
    let mut len = [0u8; 4];
    let mut input = std::io::stdin().lock();
    if input.read_exact(&mut len).is_err() {
        return;
    }
    let len = u32::from_le_bytes(len);
    if len > 4 << 20 {
        return;
    }
    let mut body = vec![0; len as usize];
    if input.read_exact(&mut body).is_err() {
        return;
    }
    let reply = match serde_json::from_slice::<Value>(&body) {
        Ok(req) => relay(&req),
        Err(_) => json!({"ok": false, "error": "bad message"}),
    };
    let out = reply.to_string();
    let mut stdout = std::io::stdout().lock();
    let _ = stdout.write_all(&(out.len() as u32).to_le_bytes());
    let _ = stdout.write_all(out.as_bytes());
    let _ = stdout.flush();
}

fn relay(req: &Value) -> Value {
    let data = util::data_dir();
    if let Some(v) = ipc::send(&data, req) {
        return v;
    }
    let failed = json!({"ok": false, "error": "Dz Download Manager could not start"});
    if req["cmd"] == "ping" {
        return json!({"ok": true, "running": false});
    }
    let Some(exe) = std::env::current_exe().ok().map(|p| p.with_file_name("dzdm.exe")) else { return failed };
    let start = |flags: u32| {
        Command::new(&exe)
            .arg("--hidden")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(flags)
            .spawn()
    };
    // Leave the browser's job when allowed, so closing it does not stop the downloads.
    if start(DETACHED_PROCESS | CREATE_BREAKAWAY_FROM_JOB).or_else(|_| start(DETACHED_PROCESS)).is_err() {
        return failed;
    }
    for _ in 0..60 {
        std::thread::sleep(Duration::from_millis(200));
        if let Some(v) = ipc::send(&data, req) {
            return v;
        }
    }
    failed
}
