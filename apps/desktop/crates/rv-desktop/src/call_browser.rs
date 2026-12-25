//! Linux builds WebKitGTK without WebRTC, which a call's page needs: there the
//! page opens as an app window of a Chromium browser, when one is installed.

use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};

const APP_MODE_BROWSERS: [&str; 9] = [
    "chromium",
    "chromium-browser",
    "google-chrome",
    "google-chrome-stable",
    "brave",
    "brave-browser",
    "microsoft-edge",
    "microsoft-edge-stable",
    "vivaldi",
];

/// The call in an app window on a profile kept under the app's data folder across calls.
pub fn open(url: &str) -> Result<(), String> {
    let browser = APP_MODE_BROWSERS.iter().find_map(glib::find_program_in_path).ok_or("no Chromium browser")?;
    name_window(&browser, url);
    let profile = glib::user_data_dir().join("rocket-vibe-rs/call-window");
    let mut child = Command::new(&browser)
        .arg(format!("--app={url}"))
        .arg(format!("--user-data-dir={}", profile.display()))
        .arg("--class=rocket-vibe-call")
        .args(["--no-first-run", "--no-default-browser-check"])
        .spawn()
        .map_err(|e| e.to_string())?;
    eprintln!("Call in an app window of {}", browser.display());
    std::thread::spawn(move || child.wait());
    Ok(())
}

/// What a call window entry carries, to find the ones left by earlier calls.
const CALL_ENTRY_MARK: &str = "X-RocketVibe-Call=true";

/// The desktop names a window's icon after a desktop entry with its app id.
/// The browser's window has none (on Wayland it ignores `--class` and takes
/// an id from the call's address), so the session showed a generic icon: a
/// hidden entry with our icon is written for it, and one for X11's class.
pub fn name_window(browser: &Path, url: &str) {
    let name = browser.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let prefix = match name.as_str() {
        n if n.starts_with("brave") => "brave",
        n if n.starts_with("microsoft-edge") => "msedge",
        n if n.starts_with("vivaldi") => "vivaldi",
        _ => "chrome",
    };
    let Some(wayland_id) = rv_core::call::app_window_id(prefix, url) else { return };
    let icon =
        glib::user_cache_dir().join("rocket-vibe-rs/icons/hicolor/256x256/apps").join(format!("{}.png", crate::APP_ID));
    let dir = glib::user_data_dir().join("applications");
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let current = [format!("{wayland_id}.desktop"), "rocket-vibe-call.desktop".to_owned()];
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let stale = !current.iter().any(|c| entry.file_name().to_string_lossy() == c.as_str());
            if stale && std::fs::read_to_string(entry.path()).is_ok_and(|text| text.contains(CALL_ENTRY_MARK)) {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
    for (file, class) in [(&current[0], wayland_id.as_str()), (&current[1], "rocket-vibe-call")] {
        let entry = format!(
            "[Desktop Entry]\nType=Application\nName=rocket-vibe\nIcon={}\nExec=true\nNoDisplay=true\nStartupWMClass={class}\n{CALL_ENTRY_MARK}\n",
            icon.display()
        );
        let _ = std::fs::write(dir.join(file), entry);
    }
}

/// A meeting's page on a profile of its own, to delete once the browser ended.
pub fn meeting(url: &str) -> Option<(Child, PathBuf)> {
    let browser = APP_MODE_BROWSERS.iter().find_map(glib::find_program_in_path)?;
    let dir = glib::user_cache_dir().join(format!("rv-kmeet-{}", glib::uuid_string_random()));
    std::fs::DirBuilder::new().mode(0o700).create(&dir).ok()?;
    name_window(&browser, url);
    match Command::new(browser)
        .arg(format!("--app={url}"))
        .arg(format!("--user-data-dir={}", dir.display()))
        .args(["--class=rocket-vibe-call", "--no-first-run", "--no-default-browser-check", "--disable-background-mode"])
        .spawn()
    {
        Ok(child) => Some((child, dir)),
        Err(_) => {
            let _ = std::fs::remove_dir(&dir);
            None
        }
    }
}
