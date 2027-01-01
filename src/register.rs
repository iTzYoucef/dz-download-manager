//! Tells the browsers where dzdm-host.exe is, and handles "start with Windows".
use serde_json::json;
use std::path::{Path, PathBuf};
use winreg::enums::HKEY_CURRENT_USER;
use winreg::RegKey;

pub const HOST_NAME: &str = "com.dz.downloadmanager";
/// Follows from the "key" in extension/manifest.json.
pub const EXTENSION_ID: &str = "mbjfgfgahadcojiceipgmgdkfpigbhjh";
const BROWSERS: [&str; 5] = [
    r"Software\Google\Chrome",
    r"Software\Microsoft\Edge",
    r"Software\Chromium",
    r"Software\BraveSoftware\Brave-Browser",
    r"Software\Vivaldi",
];

fn exe_dir() -> std::io::Result<PathBuf> {
    let exe = std::env::current_exe()?;
    Ok(exe.parent().unwrap_or(Path::new(".")).to_path_buf())
}

pub fn extension_dir() -> Option<PathBuf> {
    Some(exe_dir().ok()?.join("extension")).filter(|p| p.join("manifest.json").is_file())
}

/// Runs at every start, so moving the folder only needs one launch to repair the link.
pub fn browsers(data: &Path) -> std::io::Result<()> {
    let manifest = data.join(format!("{HOST_NAME}.json"));
    let body = json!({
        "name": HOST_NAME,
        "description": "Dz Download Manager",
        "path": exe_dir()?.join("dzdm-host.exe"),
        "type": "stdio",
        "allowed_origins": [format!("chrome-extension://{EXTENSION_ID}/")],
    });
    crate::util::write_atomic(&manifest, &serde_json::to_vec_pretty(&body)?)?;
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    for b in BROWSERS {
        let (key, _) = hkcu.create_subkey(format!(r"{b}\NativeMessagingHosts\{HOST_NAME}"))?;
        key.set_value("", &manifest.as_os_str())?;
    }
    Ok(())
}

const FILE_CLASS: &str = "DzDM.Torrent";
const LINK_CLASS: &str = "DzDM.Magnet";
const APP_KEY: &str = r"Software\DzDownloadManager\Capabilities";
pub const APP_NAME: &str = "Dz Download Manager";

/// Lets Windows offer this app for torrents. It does not take them from another app.
pub fn torrents() -> std::io::Result<()> {
    let exe = std::env::current_exe()?;
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let set = |path: &str, name: &str, value: &str| hkcu.create_subkey(path)?.0.set_value(name, &value);
    let classes = r"Software\Classes";
    for (class, title) in [(FILE_CLASS, "Torrent file"), (LINK_CLASS, "URL:Magnet link")] {
        set(&format!(r"{classes}\{class}"), "", title)?;
        set(&format!(r"{classes}\{class}\DefaultIcon"), "", &format!("\"{}\",0", exe.display()))?;
        set(&format!(r"{classes}\{class}\shell\open\command"), "", &format!("\"{}\" \"%1\"", exe.display()))?;
    }
    set(&format!(r"{classes}\{LINK_CLASS}"), "URL Protocol", "")?;
    set(&format!(r"{classes}\.torrent\OpenWithProgids"), FILE_CLASS, "")?;
    set(APP_KEY, "ApplicationName", APP_NAME)?;
    set(APP_KEY, "ApplicationDescription", "Downloads files, videos and torrents")?;
    set(&format!(r"{APP_KEY}\FileAssociations"), ".torrent", FILE_CLASS)?;
    set(&format!(r"{APP_KEY}\URLAssociations"), "magnet", LINK_CLASS)?;
    set(r"Software\RegisteredApplications", APP_NAME, APP_KEY)
}

/// Whether torrent files and magnet links open here.
pub fn is_default() -> bool {
    let Ok(exe) = std::env::current_exe() else { return false };
    let ours = |p: Option<PathBuf>| p.is_some_and(|p| p.as_os_str().eq_ignore_ascii_case(exe.as_os_str()));
    ours(crate::win::opens_with(".torrent")) && ours(crate::win::opens_with("magnet"))
}

/// Takes what an app may take. Where the user once picked another app, Windows only lets the user
/// change it: then this returns false and its settings page has to be shown.
pub fn make_default() -> std::io::Result<bool> {
    torrents()?;
    let exe = std::env::current_exe()?;
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let set = |path: &str, name: &str, value: &str| hkcu.create_subkey(path)?.0.set_value(name, &value);
    set(r"Software\Classes\.torrent", "", FILE_CLASS)?;
    set(r"Software\Classes\magnet", "", "URL:Magnet link")?;
    set(r"Software\Classes\magnet", "URL Protocol", "")?;
    set(r"Software\Classes\magnet\DefaultIcon", "", &format!("\"{}\",0", exe.display()))?;
    set(r"Software\Classes\magnet\shell\open\command", "", &format!("\"{}\" \"%1\"", exe.display()))?;
    crate::win::associations_changed();
    Ok(is_default())
}

pub fn set_autostart(on: bool) -> std::io::Result<()> {
    let (run, _) =
        RegKey::predef(HKEY_CURRENT_USER).create_subkey(r"Software\Microsoft\Windows\CurrentVersion\Run")?;
    if on {
        run.set_value("DzDownloadManager", &format!("\"{}\" --hidden", std::env::current_exe()?.display()))
    } else {
        match run.delete_value("DzDownloadManager") {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }
}
