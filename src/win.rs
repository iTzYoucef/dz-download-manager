//! Small Windows API wrappers.
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::AsRawHandle;
use std::path::Path;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{CloseHandle, LocalFree, HANDLE};
use windows_sys::Win32::Security::Cryptography::*;
use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows_sys::Win32::System::Ioctl::FSCTL_SET_SPARSE;
use windows_sys::Win32::System::JobObjects::*;
use windows_sys::Win32::System::IO::DeviceIoControl;
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

fn wide(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain(Some(0)).collect()
}

/// Without this NTFS zero-fills everything before the first write of a late segment.
pub fn set_sparse(f: &std::fs::File) {
    let mut n = 0u32;
    unsafe {
        DeviceIoControl(f.as_raw_handle() as HANDLE, FSCTL_SET_SPARSE, null(), 0, null_mut(), 0, &mut n, null_mut());
    }
}

pub fn free_space(dir: &Path) -> Option<u64> {
    let mut free = 0u64;
    let ok = unsafe { GetDiskFreeSpaceExW(wide(dir.as_os_str()).as_ptr(), &mut free, null_mut(), null_mut()) };
    (ok != 0).then_some(free)
}

fn dpapi(data: &[u8], protect: bool) -> Option<Vec<u8>> {
    let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
    let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: null_mut() };
    unsafe {
        let ok = if protect {
            CryptProtectData(&input, null(), null(), null(), null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out)
        } else {
            CryptUnprotectData(&input, null_mut(), null(), null(), null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out)
        };
        if ok == 0 {
            return None;
        }
        let v = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(out.pbData as _);
        Some(v)
    }
}

/// Serde adapter: session cookies are stored encrypted for the current Windows user.
pub mod secret {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S: Serializer>(v: &str, s: S) -> Result<S::Ok, S::Error> {
        let hex = if v.is_empty() {
            String::new()
        } else {
            super::dpapi(v.as_bytes(), true).unwrap_or_default().iter().map(|b| format!("{b:02x}")).collect()
        };
        hex.serialize(s)
    }

    pub fn deserialize<'d, D: Deserializer<'d>>(d: D) -> Result<String, D::Error> {
        let hex = String::deserialize(d)?;
        let bytes: Vec<u8> = hex
            .as_bytes()
            .chunks(2)
            .filter_map(|p| u8::from_str_radix(std::str::from_utf8(p).ok()?, 16).ok())
            .collect();
        if bytes.is_empty() {
            return Ok(String::new());
        }
        Ok(super::dpapi(&bytes, false).and_then(|v| String::from_utf8(v).ok()).unwrap_or_default())
    }
}

/// Every process in the job dies when this is dropped (yt-dlp starts children of its own).
pub struct Job(HANDLE);
unsafe impl Send for Job {}
unsafe impl Sync for Job {}

impl Job {
    pub fn holding(process: HANDLE) -> Option<Job> {
        unsafe {
            let h = CreateJobObjectW(null(), null());
            if h.is_null() {
                return None;
            }
            let job = Job(h);
            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            SetInformationJobObject(
                h,
                JobObjectExtendedLimitInformation,
                &info as *const _ as *const _,
                std::mem::size_of_val(&info) as u32,
            );
            (AssignProcessToJobObject(h, process) != 0).then_some(job)
        }
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

pub fn shell_open(path: &Path) {
    let p = wide(path.as_os_str());
    let verb = wide(OsStr::new("open"));
    unsafe { ShellExecuteW(null_mut(), verb.as_ptr(), p.as_ptr(), null(), null(), SW_SHOWNORMAL) };
}

/// The program Windows starts for a file type (".torrent") or a kind of link ("magnet").
pub fn opens_with(what: &str) -> Option<std::path::PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::UI::Shell::*;
    let what = wide(OsStr::new(what));
    let mut buf = [0u16; 1024];
    let mut len = buf.len() as u32;
    let r = unsafe {
        AssocQueryStringW(ASSOCF_NOTRUNCATE, ASSOCSTR_EXECUTABLE, what.as_ptr(), null(), buf.as_mut_ptr(), &mut len)
    };
    let end = buf.iter().position(|c| *c == 0)?;
    (r == 0 && end > 0).then(|| std::ffi::OsString::from_wide(&buf[..end]).into())
}

pub fn associations_changed() {
    use windows_sys::Win32::UI::Shell::*;
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED as i32, SHCNF_IDLIST, null(), null()) };
}

pub fn reveal(path: &Path) {
    use std::os::windows::process::CommandExt;
    let _ = std::process::Command::new("explorer.exe").raw_arg(format!("/select,\"{}\"", path.display())).spawn();
}

/// Same "came from the internet" mark browsers set, so SmartScreen and Office stay in the loop.
pub fn mark_from_web(path: &Path) {
    let mut ads = path.as_os_str().to_owned();
    ads.push(":Zone.Identifier");
    let _ = std::fs::write(ads, "[ZoneTransfer]\r\nZoneId=3\r\n");
}

/// Aero: lets the blurred desktop show wherever the page is translucent, with rounded corners.
/// Windows shows a plain colour by itself when transparency effects are off.
pub fn aero(hwnd: isize, dark: bool) {
    use windows_sys::Win32::Graphics::Dwm::*;
    let set = |attr: i32, v: i32| unsafe {
        DwmSetWindowAttribute(hwnd as _, attr as u32, &v as *const i32 as *const _, 4);
    };
    set(DWMWA_USE_IMMERSIVE_DARK_MODE as i32, dark as i32);
    set(DWMWA_WINDOW_CORNER_PREFERENCE as i32, DWMWCP_ROUND as i32);
    set(DWMWA_SYSTEMBACKDROP_TYPE as i32, DWMSBT_TRANSIENTWINDOW as i32);
}

fn personalize(value: &str) -> bool {
    winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
        .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize")
        .and_then(|k| k.get_value::<u32, _>(value))
        .map_or(true, |v| v != 0)
}
pub fn transparency_on() -> bool {
    personalize("EnableTransparency")
}
pub fn system_dark() -> bool {
    !personalize("AppsUseLightTheme")
}

/// Minutes since local midnight.
pub fn local_minute() -> u32 {
    let mut t = unsafe { std::mem::zeroed() };
    unsafe { windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut t) };
    t.wHour as u32 * 60 + t.wMinute as u32
}

/// Turns the computer off after a minute, or calls that off.
pub fn power_off(on: bool) {
    use std::os::windows::process::CommandExt;
    if std::env::var_os("DZDM_NO_SHUTDOWN").is_some() {
        return;
    }
    let args: &[&str] = if on { &["/s", "/t", "60"] } else { &["/a"] };
    let _ = std::process::Command::new("shutdown.exe").args(args).creation_flags(0x0800_0000).spawn();
}

#[cfg(test)]
mod tests {
    #[test]
    fn finds_the_program_for_a_type() {
        let p = super::opens_with(".txt").unwrap();
        assert!(p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")), "{p:?}");
        assert!(super::opens_with(".no-such-type-dz").is_none_or(|p| p.ends_with("OpenWith.exe")));
        println!("torrent {:?}, magnet {:?}", super::opens_with(".torrent"), super::opens_with("magnet"));
    }

    #[test]
    fn dpapi_round_trip() {
        let enc = super::dpapi(b"sid=secret", true).unwrap();
        assert!(!enc.windows(6).any(|w| w == b"secret"));
        assert_eq!(super::dpapi(&enc, false).unwrap(), b"sid=secret");
    }
}
