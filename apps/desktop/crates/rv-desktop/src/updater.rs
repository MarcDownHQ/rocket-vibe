//! A newer release of the app: found at startup (every 6 hours at most) or on
//! demand, installed in place on Linux, through the installer on Windows, and
//! as a disk image to open on macOS, whose signed bundle must never be patched.

use std::path::{Path, PathBuf};

use rv_core::update::{self, Checked, Platform, Release};

use crate::on_tokio;

fn cache_file() -> PathBuf {
    glib::user_cache_dir().join("rocket-vibe-rs").join("update.json")
}

fn off_file() -> PathBuf {
    crate::config_dir().join("no-update-check")
}

pub fn automatic() -> bool {
    !off_file().exists()
}

pub fn set_automatic(on: bool) {
    if on {
        let _ = std::fs::remove_file(off_file());
    } else {
        let _ = std::fs::create_dir_all(crate::config_dir());
        let _ = std::fs::write(off_file(), "");
    }
}

/// The version compared against; `RV_SMOKE_UPDATE_FROM` plays an older one.
pub fn running_version() -> String {
    std::env::var("RV_SMOKE_UPDATE_FROM").unwrap_or_else(|_| env!("CARGO_PKG_VERSION").to_owned())
}

fn load() -> Checked {
    std::fs::read_to_string(cache_file())
        .ok()
        .and_then(|text| Checked::from_json(&text))
        .unwrap_or_default()
        .for_platform(Platform::current())
}

fn save(checked: &Checked) {
    let file = cache_file();
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(file, checked.to_json());
}

fn now_ms() -> i64 {
    glib::real_time() / 1000
}

/// The release to offer now, and whether a fresh check is due.
pub fn offered() -> (Option<Release>, bool) {
    let checked = load();
    (checked.offer(&running_version()).cloned(), checked.due(now_ms()))
}

/// Asks GitHub; the newer release, if any, is `Ok(Some)` even when dismissed.
pub async fn check() -> Result<Option<Release>, String> {
    let releases = on_tokio(update::fetch_releases()).await?;
    let latest = update::latest(&releases, Platform::current());
    let mut checked = load();
    checked.at_ms = now_ms();
    checked.latest = latest.clone();
    save(&checked);
    Ok(latest.filter(|r| update::is_newer(&r.version, &running_version())))
}

pub fn dismiss(version: &str) {
    let mut checked = load();
    checked.dismissed = Some(version.to_owned());
    save(&checked);
}

fn staging_dir() -> PathBuf {
    glib::user_cache_dir().join("rocket-vibe-rs").join("update")
}

/// Downloads `url`; `progress` gets the fraction done, on a tokio thread.
async fn fetch(url: String, dest: PathBuf, progress: impl Fn(f64) + Send + Sync + 'static) -> Result<(), String> {
    on_tokio(async move {
        update::download(&url, &dest, move |done, total| {
            if let Some(total) = total.filter(|t| *t > 0) {
                progress(done as f64 / total as f64);
            }
        })
        .await
    })
    .await
}

#[cfg(unix)]
fn make_executable(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))
}

#[cfg(not(unix))]
fn make_executable(_path: &Path) -> std::io::Result<()> {
    Ok(())
}

/// The running binary, or the AppImage holding it. Resolved once: after an
/// update renamed a new binary over it, Linux names the old one
/// "<path> (deleted)", which no longer resolves.
pub fn running_file() -> Result<PathBuf, String> {
    static RUNNING: std::sync::OnceLock<Result<PathBuf, String>> = std::sync::OnceLock::new();
    RUNNING
        .get_or_init(|| {
            let path = match std::env::var_os("APPIMAGE").filter(|path| !path.is_empty()) {
                Some(appimage) => PathBuf::from(appimage),
                None => std::env::current_exe().map_err(|e| e.to_string())?,
            };
            std::fs::canonicalize(path).map_err(|e| e.to_string())
        })
        .clone()
}

/// Each source copied beside its target and made executable, then all renamed
/// over their targets: a failed copy leaves the installation untouched.
fn replace_files(files: &[(PathBuf, PathBuf)]) -> Result<(), String> {
    let mut staged: Vec<(PathBuf, &Path)> = Vec::new();
    let cleanup = |staged: &[(PathBuf, &Path)]| {
        for (stage, _) in staged {
            let _ = std::fs::remove_file(stage);
        }
    };
    for (source, target) in files {
        let Some(name) = target.file_name() else {
            cleanup(&staged);
            return Err(format!("{} has no file name", target.display()));
        };
        let stage = target.with_file_name(format!(".{}.new", name.to_string_lossy()));
        let copied = std::fs::copy(source, &stage).map(|_| ()).and_then(|()| make_executable(&stage));
        staged.push((stage, target));
        if let Err(e) = copied {
            cleanup(&staged);
            return Err(e.to_string());
        }
    }
    for (done, (stage, target)) in staged.iter().enumerate() {
        if let Err(e) = std::fs::rename(stage, target) {
            cleanup(&staged[done..]);
            return Err(e.to_string());
        }
    }
    Ok(())
}

/// The new AppImage downloaded beside the one running, then put in its place.
async fn install_appimage(asset: &update::Asset, progress: impl Fn(f64) + Send + Sync + 'static) -> Result<(), String> {
    if !Platform::LinuxAppImage.asset_suffix().is_some_and(|suffix| asset.name.ends_with(suffix)) {
        return Err(format!("{} is not an AppImage", asset.name));
    }
    let dir = staging_dir();
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let download = dir.join(&asset.name);
    fetch(asset.url.clone(), download.clone(), progress).await?;
    let result = running_file().and_then(|running| replace_files(&[(download, running)]));
    let _ = std::fs::remove_dir_all(&dir);
    result
}

/// An install made by the installer, which it can upgrade; not the zip.
#[cfg(windows)]
fn installed_by_setup() -> bool {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent()?.parent().map(|app| app.join("unins000.exe")))
        .is_some_and(|uninstaller| uninstaller.exists())
}

#[cfg(windows)]
async fn run_installer(asset: &update::Asset, progress: impl Fn(f64) + Send + Sync + 'static) -> Result<(), String> {
    let dir = std::env::temp_dir().join("rocket-vibe-update");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let setup = dir.join(&asset.name);
    fetch(asset.url.clone(), setup.clone(), progress).await?;
    std::process::Command::new(&setup)
        .args(["/SILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/relaunch=1"])
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// What installing a release left to do.
pub enum Installed {
    /// The new binary is in place: restart to run it.
    Replaced,
    /// The installer runs now: the app must quit.
    InstallerStarted,
    /// A disk image to open, for the user to copy the app.
    Image(PathBuf),
    /// A package to open in the system's installer.
    Package(PathBuf),
    /// Nothing to install here: the release page is to be opened instead.
    Page,
}

/// Downloads and installs `release` the way this platform can.
pub async fn install(release: &Release, progress: impl Fn(f64) + Send + Sync + 'static) -> Result<Installed, String> {
    let Some(asset) = release.asset.clone() else { return Ok(Installed::Page) };
    match Platform::current() {
        Some(Platform::LinuxAppImage) => match install_appimage(&asset, progress).await {
            Ok(()) => Ok(Installed::Replaced),
            Err(e) => {
                eprintln!("In-place update failed: {e}");
                Ok(Installed::Page)
            }
        },
        Some(Platform::LinuxDeb | Platform::LinuxRpm) => {
            let package = crate::media::download_path(&asset.name);
            fetch(asset.url.clone(), package.clone(), progress).await?;
            Ok(Installed::Package(package))
        }
        #[cfg(windows)]
        Some(Platform::WindowsX86_64) if installed_by_setup() => {
            run_installer(&asset, progress).await.map(|()| Installed::InstallerStarted)
        }
        Some(Platform::MacosArm64) => {
            let image = crate::media::download_path(&asset.name);
            fetch(asset.url.clone(), image.clone(), progress).await?;
            Ok(Installed::Image(image))
        }
        _ => Ok(Installed::Page),
    }
}

static RELAUNCH: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Asks for the freshly installed binary to replace this process once the
/// app has quit (`exec_if_relaunching`). A child started to relaunch it raced
/// the single instance still quitting, and some sessions kill what a quitting
/// app leaves behind.
pub fn relaunch() -> bool {
    can_relaunch() && !RELAUNCH.swap(true, std::sync::atomic::Ordering::SeqCst)
}

/// What makes the AppImage's launcher offer the system's Vulkan drivers too.
const SYSTEM_DRIVERS: &str = "SHARUN_ALLOW_SYS_VKICD";
/// The launcher takes its own variable away before the app starts: this one stays.
const DRIVERS_TRIED: &str = "RV_SYSTEM_DRIVERS_TRIED";
static WITH_SYSTEM_DRIVERS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// For an AppImage none of whose own drivers found a graphics card: the same
/// file started again, with the system's drivers beside them. Once only.
pub fn relaunch_with_system_drivers() -> bool {
    let bundled = std::env::var_os("APPIMAGE").is_some_and(|file| !file.is_empty());
    let again = bundled && std::env::var_os(DRIVERS_TRIED).is_none() && relaunch();
    WITH_SYSTEM_DRIVERS.store(again, std::sync::atomic::Ordering::SeqCst);
    again
}

pub fn can_relaunch() -> bool {
    running_file().is_ok()
}

/// After the app quit: the new binary in place of this process, if asked.
#[cfg(unix)]
pub fn exec_if_relaunching() {
    use std::os::unix::process::CommandExt as _;
    if !RELAUNCH.load(std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    let file = match running_file() {
        Ok(file) => file,
        Err(e) => return eprintln!("Relaunch failed: {e}"),
    };
    let mut command = std::process::Command::new(file);
    let roots: Vec<String> = ["APPDIR", "SHARUN_DIR"]
        .into_iter()
        .filter_map(|key| std::env::var(key).ok())
        .filter(|r| !r.is_empty())
        .collect();
    for (key, value) in std::env::vars_os() {
        match value.to_str().and_then(|value| outside_bundle(value, &roots)) {
            Some(kept) if kept.is_empty() => command.env_remove(key),
            Some(kept) => command.env(key, kept),
            None => &mut command,
        };
    }
    if WITH_SYSTEM_DRIVERS.load(std::sync::atomic::Ordering::SeqCst) {
        command.args(std::env::args_os().skip(1)).env(SYSTEM_DRIVERS, "1").env(DRIVERS_TRIED, "1");
    }
    eprintln!("Relaunch failed: {}", command.exec());
}

/// `value` without its `:`-separated entries inside one of the AppImage mounts
/// `roots`, or `None` when it has none. The new AppImage mounts elsewhere and
/// sets its variables only where they are unset, so the relaunched app would
/// otherwise keep loading data and libraries from the old mount.
#[cfg(unix)]
fn outside_bundle(value: &str, roots: &[String]) -> Option<String> {
    let inside = |entry: &str| {
        roots
            .iter()
            .any(|root| entry.strip_prefix(root.as_str()).is_some_and(|rest| rest.is_empty() || rest.starts_with('/')))
    };
    value.split(':').any(inside).then(|| value.split(':').filter(|entry| !inside(entry)).collect::<Vec<_>>().join(":"))
}

#[cfg(not(unix))]
pub fn exec_if_relaunching() {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_copy_installs_nothing() {
        let dir = std::env::temp_dir().join(format!("rv-update-failed-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("new-voice"), "new").unwrap();
        std::fs::write(dir.join("rv-voice"), "old").unwrap();
        let files = [(dir.join("new-voice"), dir.join("rv-voice")), (dir.join("missing"), dir.join("rocket-vibe-gtk"))];
        assert!(replace_files(&files).is_err());
        assert_eq!(std::fs::read_to_string(dir.join("rv-voice")).unwrap(), "old");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_relaunch_drops_the_old_mount_from_the_environment() {
        let roots = ["/tmp/.mount_rockerOLD".to_owned()];
        assert_eq!(outside_bundle("/usr/share", &roots), None);
        assert_eq!(outside_bundle("/tmp/.mount_rockerOLDER/share", &roots), None);
        assert_eq!(outside_bundle("/tmp/.mount_rockerOLD", &roots).as_deref(), Some(""));
        assert_eq!(
            outside_bundle("/tmp/.mount_rockerOLD/bin:/tmp/.mount_rockerOLD/bin:/usr/bin:/bin", &roots).as_deref(),
            Some("/usr/bin:/bin")
        );
        assert_eq!(outside_bundle("/tmp/.mount_rockerOLD/share/terminfo", &roots).as_deref(), Some(""));
    }
}
