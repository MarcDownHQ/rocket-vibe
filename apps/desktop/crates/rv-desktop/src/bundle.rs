//! Where a packaged app keeps the data it carries beside its binary: the
//! Windows folder's `share`, the macOS bundle's `Resources/share`, the
//! AppImage's `share` (sharun names its root in `SHARUN_DIR`).

use std::path::PathBuf;

pub fn share_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = ["SHARUN_DIR", "APPDIR"]
        .into_iter()
        .filter_map(std::env::var_os)
        .filter(|root| !root.is_empty())
        .map(|root| PathBuf::from(root).join("share"))
        .collect();
    if let Some(bin) = std::env::current_exe().ok().and_then(|exe| exe.parent().map(std::path::Path::to_path_buf)) {
        dirs.extend([bin.join("../share"), bin.join("../Resources/share")]);
    }
    dirs.dedup();
    dirs
}

/// A program shipped with the app: beside it, or in the AppImage's `bin`,
/// where sharun runs the app through its bundled loader and the current
/// executable is that loader.
pub fn program(name: &str) -> Option<PathBuf> {
    let beside = std::env::current_exe().ok().and_then(|exe| Some(exe.parent()?.join(name)));
    let bundled = ["SHARUN_DIR", "APPDIR"]
        .into_iter()
        .filter_map(std::env::var_os)
        .filter(|root| !root.is_empty())
        .map(|root| PathBuf::from(root).join("bin").join(name));
    beside.into_iter().chain(bundled).find(|path| path.is_file())
}

/// Points GStreamer at the plugins RocketVibe.app carries. To call first
/// thing in `main`, while the process has one thread.
#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
pub fn gstreamer() {
    let contents = std::env::current_exe().ok().and_then(|exe| Some(exe.parent()?.parent()?.to_path_buf()));
    let Some(contents) = contents.filter(|contents| contents.join("Resources/share").is_dir()) else { return };
    let cache = glib::user_cache_dir().join("rocket-vibe-rs");
    let _ = std::fs::create_dir_all(&cache);
    let set = |key: &str, value: PathBuf| {
        // SAFETY: the process has one thread, as asked above.
        let _ = unsafe { glib::setenv(key, value, true) };
    };
    set("GST_PLUGIN_SYSTEM_PATH", contents.join("Resources/lib/gstreamer-1.0"));
    set("GST_PLUGIN_SCANNER", contents.join("MacOS/gst-plugin-scanner"));
    set("GST_REGISTRY", cache.join("gstreamer-registry.bin"));
}
