//! New versions of the desktop app, from the repository's GitHub releases.
//! The monorepo tags each app apart (`desktop-v0.3.0`, `mobile-v0.3.0`): only
//! the desktop's count, and only the asset built for this platform. Nothing
//! downloaded is kept unless its minisign signature, `<asset>.minisig`,
//! verifies under `RELEASE_PUBLIC_KEY`.

use std::path::Path;
use std::time::Duration;

use minisign_verify::{PublicKey, Signature};
use serde_json::{Value, json};

pub const REPO: &str = "MarcDownHQ/rocket-vibe";
pub const TAG_PREFIX: &str = "desktop-v";
pub const CHECK_EVERY_MS: i64 = 6 * 60 * 60 * 1000;

/// The release signing key's public half, the second line of `minisign.pub`.
/// `.github/workflows/desktop.yml` signs every release asset with its secret
/// half, refuses to package while this is still the `UNSET-` placeholder,
/// and checks each signature against it before publishing.
pub const RELEASE_PUBLIC_KEY: &str = "RWQrEOxQxVrmjZdW60GkMwVNoY5bIokR3IIfloTzR0fDUOe3kKRELbLB";
/// A minisign signature is four short lines.
const MAX_SIGNATURE_BYTES: usize = 4096;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    /// Installed by Debian's or Ubuntu's package manager.
    LinuxDeb,
    /// Installed by Fedora's package manager.
    LinuxRpm,
    /// Running from the AppImage, which `APPIMAGE` names.
    LinuxAppImage,
    /// Built from source, an Arch package or a tarball of before 0.34.2: no
    /// download fits it, the release page is offered.
    LinuxOther,
    WindowsX86_64,
    MacosArm64,
}

/// How this Linux copy was installed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinuxInstall {
    AppImage,
    Deb,
    Rpm,
    Other,
}

/// Where the .deb, .rpm and Arch packages put the app.
const PACKAGED_BINARY: &str = "/usr/bin/rocket-vibe-gtk";

impl LinuxInstall {
    fn current() -> LinuxInstall {
        if std::env::var_os("APPIMAGE").is_some_and(|path| !path.is_empty()) {
            return LinuxInstall::AppImage;
        }
        let packaged = std::env::current_exe().is_ok_and(|exe| exe == Path::new(PACKAGED_BINARY));
        if !packaged {
            return LinuxInstall::Other;
        }
        std::fs::read_to_string("/etc/os-release").map_or(LinuxInstall::Other, |text| LinuxInstall::packaged_on(&text))
    }

    /// The package a distribution takes, from its `/etc/os-release`.
    fn packaged_on(os_release: &str) -> LinuxInstall {
        let ids: Vec<&str> = os_release
            .lines()
            .filter_map(|line| line.strip_prefix("ID=").or_else(|| line.strip_prefix("ID_LIKE=")))
            .flat_map(|value| value.trim_matches(['"', '\'']).split_whitespace())
            .collect();
        if ids.iter().any(|id| matches!(*id, "debian" | "ubuntu")) {
            LinuxInstall::Deb
        } else if ids.iter().any(|id| matches!(*id, "fedora" | "rhel")) {
            LinuxInstall::Rpm
        } else {
            LinuxInstall::Other
        }
    }
}

impl Platform {
    pub fn current() -> Option<Platform> {
        let linux = if cfg!(target_os = "linux") { LinuxInstall::current() } else { LinuxInstall::Other };
        Platform::of(std::env::consts::OS, std::env::consts::ARCH, linux)
    }

    fn of(os: &str, arch: &str, linux: LinuxInstall) -> Option<Platform> {
        match (os, arch) {
            ("linux", "x86_64") => Some(match linux {
                LinuxInstall::AppImage => Platform::LinuxAppImage,
                LinuxInstall::Deb => Platform::LinuxDeb,
                LinuxInstall::Rpm => Platform::LinuxRpm,
                LinuxInstall::Other => Platform::LinuxOther,
            }),
            ("windows", "x86_64") => Some(Platform::WindowsX86_64),
            ("macos", "aarch64") => Some(Platform::MacosArm64),
            _ => None,
        }
    }

    /// What `.github/workflows/desktop.yml` names this platform's download.
    pub fn asset_suffix(self) -> Option<&'static str> {
        match self {
            Platform::LinuxDeb => Some("-linux-x86_64.deb"),
            Platform::LinuxRpm => Some("-linux-x86_64.rpm"),
            Platform::LinuxAppImage => Some("-linux-x86_64.AppImage"),
            Platform::LinuxOther => None,
            Platform::WindowsX86_64 => Some("-windows-x86_64-setup.exe"),
            Platform::MacosArm64 => Some("-macos-arm64.dmg"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asset {
    pub name: String,
    pub url: String,
    pub size: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    /// The release's page, with its notes.
    pub page: String,
    /// None when the release carries nothing for this platform.
    pub asset: Option<Asset>,
}

/// `0.3.0`, `v0.3.0`, `0.3` → (0, 3, 0). A pre-release suffix is ignored.
pub fn parse_version(text: &str) -> Option<(u64, u64, u64)> {
    let core = text.trim().trim_start_matches(['v', 'V']).split(['-', '+']).next()?;
    let mut parts = core.split('.').map(|p| p.parse::<u64>().ok());
    let major = parts.next()??;
    let minor = parts.next().unwrap_or(Some(0))?;
    let patch = parts.next().unwrap_or(Some(0))?;
    Some((major, minor, patch))
}

pub fn is_newer(candidate: &str, current: &str) -> bool {
    match (parse_version(candidate), parse_version(current)) {
        (Some(a), Some(b)) => a > b,
        _ => false,
    }
}

fn release_of(entry: &Value, platform: Option<Platform>) -> Option<Release> {
    if entry["draft"].as_bool() == Some(true) || entry["prerelease"].as_bool() == Some(true) {
        return None;
    }
    let version = entry["tag_name"].as_str()?.strip_prefix(TAG_PREFIX)?;
    parse_version(version)?;
    let asset = platform.and_then(|p| {
        entry["assets"].as_array()?.iter().find_map(|a| {
            let name = a["name"].as_str()?;
            p.asset_suffix().is_some_and(|suffix| name.ends_with(suffix)).then(|| Asset {
                name: name.to_owned(),
                url: a["browser_download_url"].as_str().unwrap_or_default().to_owned(),
                size: a["size"].as_u64().unwrap_or(0),
            })
        })
    });
    Some(Release {
        version: version.to_owned(),
        page: entry["html_url"].as_str().unwrap_or_default().to_owned(),
        asset: asset.filter(|a| !a.url.is_empty()),
    })
}

/// The newest desktop release in GitHub's release list, drafts and
/// pre-releases aside.
pub fn latest(releases: &Value, platform: Option<Platform>) -> Option<Release> {
    releases
        .as_array()?
        .iter()
        .filter_map(|entry| release_of(entry, platform))
        .max_by_key(|r| parse_version(&r.version))
}

/// The newest release when it is newer than `current`.
pub fn available(releases: &Value, current: &str, platform: Option<Platform>) -> Option<Release> {
    latest(releases, platform).filter(|r| is_newer(&r.version, current))
}

/// The last check: when, and the newest release it saw.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Checked {
    pub at_ms: i64,
    pub latest: Option<Release>,
    /// The version whose notice was closed: not shown again.
    pub dismissed: Option<String>,
}

impl Checked {
    pub fn due(&self, now_ms: i64) -> bool {
        self.at_ms == 0 || now_ms.saturating_sub(self.at_ms) >= CHECK_EVERY_MS || now_ms < self.at_ms
    }

    /// The release to offer when running `current`.
    pub fn offer(&self, current: &str) -> Option<&Release> {
        self.latest
            .as_ref()
            .filter(|r| is_newer(&r.version, current) && self.dismissed.as_deref() != Some(r.version.as_str()))
    }

    pub fn to_json(&self) -> String {
        let latest = self.latest.as_ref().map(|r| {
            json!({
                "version": r.version,
                "page": r.page,
                "asset": r.asset.as_ref().map(|a| json!({"name": a.name, "url": a.url, "size": a.size})),
            })
        });
        json!({"at_ms": self.at_ms, "latest": latest, "dismissed": self.dismissed}).to_string()
    }

    /// A check made for another kind of install (a package's, before the
    /// AppImage) names the wrong download: it is forgotten, and due again.
    pub fn for_platform(self, platform: Option<Platform>) -> Checked {
        let fits = |r: &Release| match (&r.asset, platform) {
            (Some(asset), Some(p)) => p.asset_suffix().is_some_and(|suffix| asset.name.ends_with(suffix)),
            (Some(_), None) => false,
            (None, _) => true,
        };
        if self.latest.as_ref().is_none_or(fits) {
            return self;
        }
        Checked { at_ms: 0, latest: None, ..self }
    }

    pub fn from_json(text: &str) -> Option<Checked> {
        let v: Value = serde_json::from_str(text).ok()?;
        let latest = v["latest"].as_object().and_then(|r| {
            Some(Release {
                version: r.get("version")?.as_str()?.to_owned(),
                page: r.get("page").and_then(Value::as_str).unwrap_or_default().to_owned(),
                asset: r.get("asset").and_then(Value::as_object).and_then(|a| {
                    Some(Asset {
                        name: a.get("name")?.as_str()?.to_owned(),
                        url: a.get("url")?.as_str()?.to_owned(),
                        size: a.get("size").and_then(Value::as_u64).unwrap_or(0),
                    })
                }),
            })
        });
        Some(Checked {
            at_ms: v["at_ms"].as_i64().unwrap_or(0),
            latest,
            dismissed: v["dismissed"].as_str().map(str::to_owned),
        })
    }
}

fn client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent(concat!("rocket-vibe-desktop/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(15))
        .build()
        .map_err(|e| e.to_string())
}

/// A GitHub API answer, as JSON (the administration's latest server versions).
pub(crate) async fn github_json(url: &str) -> Result<Value, String> {
    let response = client()?
        .get(url)
        .header("Accept", "application/vnd.github+json")
        .timeout(Duration::from_secs(20))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !response.status().is_success() {
        return Err(format!("GitHub answered {}", response.status()));
    }
    response.json().await.map_err(|e| e.to_string())
}

/// Where the release list is read: `ROCKET_VIBE_RELEASES` (as
/// `scripts/install.sh` takes it) in a debug build only, GitHub otherwise.
fn releases_url(overridden: Option<String>, debug: bool) -> String {
    overridden
        .filter(|url| debug && !url.is_empty())
        .unwrap_or_else(|| format!("https://api.github.com/repos/{REPO}/releases?per_page=30"))
}

/// GitHub's release list for the repository, newest first.
pub async fn fetch_releases() -> Result<Value, String> {
    let url = releases_url(std::env::var("ROCKET_VIBE_RELEASES").ok(), cfg!(debug_assertions));
    let response = client()?
        .get(url)
        .header("Accept", "application/vnd.github+json")
        .timeout(Duration::from_secs(30))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !response.status().is_success() {
        return Err(format!("GitHub answered {}", response.status()));
    }
    response.json().await.map_err(|e| e.to_string())
}

/// The signature published beside `url`, `<url>.minisig`.
async fn fetch_signature(client: &reqwest::Client, url: &str) -> Result<Signature, String> {
    let mut response = client.get(format!("{url}.minisig")).send().await.map_err(|e| e.to_string())?;
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return Err("the release carries no signature for this download".into());
    }
    if !response.status().is_success() {
        return Err(format!("signature download answered {}", response.status()));
    }
    let too_large = || "the release signature is not a minisign signature".to_owned();
    if response.content_length().is_some_and(|n| n > MAX_SIGNATURE_BYTES as u64) {
        return Err(too_large());
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|e| e.to_string())? {
        if bytes.len() + chunk.len() > MAX_SIGNATURE_BYTES {
            return Err(too_large());
        }
        bytes.extend_from_slice(&chunk);
    }
    let text = String::from_utf8(bytes).map_err(|_| too_large())?;
    Signature::decode(&text).map_err(|_| too_large())
}

/// Downloads `url` into `dest`, reporting (bytes so far, total when known),
/// and keeps it only when its release signature verifies.
pub async fn download(url: &str, dest: &Path, progress: impl Fn(u64, Option<u64>)) -> Result<(), String> {
    download_signed(url, dest, RELEASE_PUBLIC_KEY, progress).await
}

async fn download_signed(
    url: &str,
    dest: &Path,
    public_key: &str,
    progress: impl Fn(u64, Option<u64>),
) -> Result<(), String> {
    use tokio::io::AsyncWriteExt;
    let key = PublicKey::from_base64(public_key).map_err(|_| "this build carries no release signing key".to_owned())?;
    let client = client()?;
    let signature = fetch_signature(&client, url).await?;
    let mut verifier = key.verify_stream(&signature).map_err(|e| format!("release signature refused: {e}"))?;
    let mut response = client.get(url).send().await.map_err(|e| e.to_string())?;
    if !response.status().is_success() {
        return Err(format!("download answered {}", response.status()));
    }
    let total = response.content_length();
    let (partial, file) = crate::partial::sibling(dest).map_err(|e| e.to_string())?;
    let mut file = tokio::fs::File::from_std(file);
    let written = async {
        let mut done = 0u64;
        while let Some(chunk) = response.chunk().await.map_err(|e| e.to_string())? {
            verifier.update(&chunk);
            file.write_all(&chunk).await.map_err(|e| e.to_string())?;
            done += chunk.len() as u64;
            progress(done, total);
        }
        file.flush().await.map_err(|e| e.to_string())?;
        drop(file);
        if total.is_some_and(|t| t != done) {
            return Err("download cut short".to_owned());
        }
        verifier.finalize().map_err(|_| "the download does not match its release signature".to_owned())?;
        tokio::fs::rename(&partial, dest).await.map_err(|e| e.to_string())
    }
    .await;
    if written.is_err() {
        let _ = tokio::fs::remove_file(&partial).await;
    }
    written
}

#[cfg(test)]
mod tests {
    use super::*;

    fn releases() -> Value {
        json!([
            {"tag_name": "mobile-v0.9.0", "html_url": "m", "draft": false, "prerelease": false,
             "assets": [{"name": "rocket-vibe-mobile-0.9.0.apk", "browser_download_url": "apk", "size": 1}]},
            {"tag_name": "desktop-v0.10.0", "html_url": "draft", "draft": true, "prerelease": false, "assets": []},
            {"tag_name": "desktop-v0.4.0-rc1", "html_url": "rc", "draft": false, "prerelease": true, "assets": []},
            {"tag_name": "desktop-v0.3.0", "html_url": "https://github.com/x/releases/tag/desktop-v0.3.0",
             "draft": false, "prerelease": false, "assets": [
                {"name": "rocket-vibe-desktop-0.3.0-linux-x86_64.deb", "browser_download_url": "deb", "size": 30},
                {"name": "rocket-vibe-desktop-0.3.0-linux-x86_64.rpm", "browser_download_url": "rpm", "size": 31},
                {"name": "rocket-vibe-desktop-0.3.0-linux-x86_64.pkg.tar.zst", "browser_download_url": "arch", "size": 32},
                {"name": "rocket-vibe-desktop-0.3.0-linux-x86_64.AppImage", "browser_download_url": "appimage", "size": 35},
                {"name": "rocket-vibe-desktop-0.3.0-windows-x86_64.zip", "browser_download_url": "zip", "size": 40},
                {"name": "rocket-vibe-desktop-0.3.0-windows-x86_64-setup.exe", "browser_download_url": "exe", "size": 50},
                {"name": "rocket-vibe-desktop-0.3.0-macos-arm64.dmg", "browser_download_url": "dmg", "size": 60}]},
            {"tag_name": "desktop-v0.2.0", "html_url": "old", "draft": false, "prerelease": false, "assets": []}
        ])
    }

    const TEST_KEY: &str = "RWTceED6lngcT6ayiGsgti6zqVkMdxYdXqPOFG/rttJhY9cJhjx6QXXW";
    const PAYLOAD: &[u8] = include_bytes!("../tests/fixtures/update/payload.bin");
    const SIGNED: &str = include_str!("../tests/fixtures/update/payload.bin.minisig");
    const OTHER_KEY: &str = include_str!("../tests/fixtures/update/other-key.minisig");
    const LEGACY: &str = include_str!("../tests/fixtures/update/legacy.minisig");

    #[test]
    fn the_shipped_key_is_the_placeholder_or_a_minisign_key() {
        assert!(RELEASE_PUBLIC_KEY.starts_with("UNSET-") || PublicKey::from_base64(RELEASE_PUBLIC_KEY).is_ok());
        assert!(include_str!("../tests/fixtures/update/test-key.pub").contains(TEST_KEY));
    }

    #[test]
    fn the_release_list_moves_only_in_a_debug_build() {
        let github = format!("https://api.github.com/repos/{REPO}/releases?per_page=30");
        let local = Some("http://127.0.0.1:8000/releases.json".to_owned());
        assert_eq!(releases_url(local.clone(), true), "http://127.0.0.1:8000/releases.json");
        assert_eq!(releases_url(local, false), github);
        assert_eq!(releases_url(Some(String::new()), true), github);
        assert_eq!(releases_url(None, true), github);
    }

    type Served = Vec<(&'static str, Vec<u8>)>;

    /// Serves `files` by path, 404 for anything else; the requests' paths.
    async fn serving(files: Served) -> (String, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let log = seen.clone();
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let mut request = Vec::new();
                let mut buf = [0u8; 1024];
                while !request.windows(4).any(|w| w == b"\r\n\r\n") {
                    match socket.read(&mut buf).await {
                        Ok(0) | Err(_) => break,
                        Ok(n) => request.extend_from_slice(&buf[..n]),
                    }
                }
                let line = String::from_utf8_lossy(&request).lines().next().unwrap_or_default().to_owned();
                let path = line.split(' ').nth(1).unwrap_or_default().to_owned();
                log.lock().unwrap().push(path.clone());
                let (status, body) = match files.iter().find(|(p, _)| *p == path) {
                    Some((_, body)) => ("200 OK", body.clone()),
                    None => ("404 Not Found", Vec::new()),
                };
                let head = format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                let _ = socket.write_all(head.as_bytes()).await;
                let _ = socket.write_all(&body).await;
            }
        });
        (base, seen)
    }

    fn scratch() -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("rv-update-{:x}", fastrand::u64(..)));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn left_in(dir: &Path) -> Vec<String> {
        std::fs::read_dir(dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect()
    }

    #[tokio::test]
    async fn a_signed_download_is_kept() {
        let (base, seen) =
            serving(vec![("/a.AppImage", PAYLOAD.to_vec()), ("/a.AppImage.minisig", SIGNED.as_bytes().to_vec())]).await;
        let dir = scratch();
        let dest = dir.join("a.AppImage");
        download_signed(&format!("{base}/a.AppImage"), &dest, TEST_KEY, |_, _| {}).await.unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), PAYLOAD);
        assert_eq!(left_in(&dir), vec!["a.AppImage".to_owned()]);
        assert_eq!(seen.lock().unwrap().first().map(String::as_str), Some("/a.AppImage.minisig"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn a_download_without_a_valid_signature_is_refused_and_removed() {
        let mut tampered = PAYLOAD.to_vec();
        tampered[0] ^= 1;
        let cases: Vec<(Served, &str)> = vec![
            (vec![("/a.AppImage", PAYLOAD.to_vec())], "no signature"),
            (vec![("/a.AppImage", tampered), ("/a.AppImage.minisig", SIGNED.as_bytes().to_vec())], "does not match"),
            (
                vec![("/a.AppImage", PAYLOAD.to_vec()), ("/a.AppImage.minisig", OTHER_KEY.as_bytes().to_vec())],
                "refused",
            ),
            (vec![("/a.AppImage", PAYLOAD.to_vec()), ("/a.AppImage.minisig", LEGACY.as_bytes().to_vec())], "refused"),
            (vec![("/a.AppImage", PAYLOAD.to_vec()), ("/a.AppImage.minisig", b"<html>".to_vec())], "not a minisign"),
            (vec![("/a.AppImage", PAYLOAD.to_vec()), ("/a.AppImage.minisig", vec![b'x'; 8192])], "not a minisign"),
        ];
        for (files, expected) in cases {
            let (base, _) = serving(files).await;
            let dir = scratch();
            let dest = dir.join("a.AppImage");
            let error = download_signed(&format!("{base}/a.AppImage"), &dest, TEST_KEY, |_, _| {}).await.unwrap_err();
            assert!(error.contains(expected), "{expected}: {error}");
            assert!(left_in(&dir).is_empty(), "{expected}: {:?}", left_in(&dir));
            std::fs::remove_dir_all(dir).unwrap();
        }
    }

    #[tokio::test]
    async fn a_build_without_a_release_key_installs_nothing() {
        let (base, seen) =
            serving(vec![("/a.AppImage", PAYLOAD.to_vec()), ("/a.AppImage.minisig", SIGNED.as_bytes().to_vec())]).await;
        let dir = scratch();
        let dest = dir.join("a.AppImage");
        let error = download_signed(
            &format!("{base}/a.AppImage"),
            &dest,
            "UNSET-desktop-release-minisign-public-key",
            |_, _| {},
        )
        .await
        .unwrap_err();
        assert!(error.contains("no release signing key"), "{error}");
        assert!(seen.lock().unwrap().is_empty());
        assert!(left_in(&dir).is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn versions_compare_by_number() {
        assert_eq!(parse_version("v0.3.0"), Some((0, 3, 0)));
        assert_eq!(parse_version("1.2"), Some((1, 2, 0)));
        assert_eq!(parse_version("0.4.0-rc1"), Some((0, 4, 0)));
        assert_eq!(parse_version("desktop-v0.3.0"), None);
        assert!(is_newer("0.10.0", "0.9.9"));
        assert!(!is_newer("0.3.0", "0.3.0"));
        assert!(!is_newer("garbage", "0.1.0"));
    }

    #[test]
    fn only_published_desktop_releases_count() {
        let found = latest(&releases(), Some(Platform::LinuxDeb)).unwrap();
        assert_eq!(found.version, "0.3.0");
        assert_eq!(found.page, "https://github.com/x/releases/tag/desktop-v0.3.0");
        assert_eq!(found.asset.unwrap().url, "deb");
    }

    #[test]
    fn each_platform_gets_its_own_download() {
        let asset = |p| latest(&releases(), Some(p)).unwrap().asset.unwrap().url;
        assert_eq!(asset(Platform::WindowsX86_64), "exe");
        assert_eq!(asset(Platform::MacosArm64), "dmg");
        assert_eq!(latest(&releases(), None).unwrap().asset, None);
        assert_eq!(asset(Platform::LinuxAppImage), "appimage");
        assert_eq!(asset(Platform::LinuxDeb), "deb");
        assert_eq!(asset(Platform::LinuxRpm), "rpm");
        assert_eq!(latest(&releases(), Some(Platform::LinuxOther)).unwrap().asset, None);
        assert_eq!(Platform::of("linux", "aarch64", LinuxInstall::Deb), None);
        assert_eq!(Platform::of("linux", "x86_64", LinuxInstall::AppImage), Some(Platform::LinuxAppImage));
        assert_eq!(Platform::of("linux", "x86_64", LinuxInstall::Rpm), Some(Platform::LinuxRpm));
        assert_eq!(Platform::of("linux", "x86_64", LinuxInstall::Other), Some(Platform::LinuxOther));
        assert_eq!(Platform::of("macos", "aarch64", LinuxInstall::AppImage), Some(Platform::MacosArm64));
    }

    #[test]
    fn a_packaged_install_takes_its_distributions_package() {
        let on = LinuxInstall::packaged_on;
        assert_eq!(on("NAME=\"Debian GNU/Linux\"\nID=debian\n"), LinuxInstall::Deb);
        assert_eq!(on("ID=linuxmint\nID_LIKE=\"ubuntu debian\"\n"), LinuxInstall::Deb);
        assert_eq!(on("ID=fedora\nVERSION_ID=44\n"), LinuxInstall::Rpm);
        assert_eq!(on("ID=\"almalinux\"\nID_LIKE=\"rhel centos fedora\"\n"), LinuxInstall::Rpm);
        assert_eq!(on("ID=arch\n"), LinuxInstall::Other);
        assert_eq!(on("ID=opensuse-tumbleweed\nID_LIKE=\"opensuse suse\"\n"), LinuxInstall::Other);
        assert_eq!(on("VERSION_ID=debian\n"), LinuxInstall::Other);
    }

    #[test]
    fn offered_only_when_newer_and_not_dismissed() {
        assert!(available(&releases(), "0.3.0", None).is_none());
        assert_eq!(available(&releases(), "0.2.0", None).unwrap().version, "0.3.0");
        let mut checked = Checked { at_ms: 0, latest: latest(&releases(), None), dismissed: None };
        assert!(checked.offer("0.2.0").is_some());
        assert!(checked.offer("0.3.0").is_none());
        checked.dismissed = Some("0.3.0".into());
        assert!(checked.offer("0.2.0").is_none());
    }

    #[test]
    fn a_check_is_due_every_six_hours() {
        let checked = Checked { at_ms: 1_000, ..Default::default() };
        assert!(!checked.due(1_000 + CHECK_EVERY_MS - 1));
        assert!(checked.due(1_000 + CHECK_EVERY_MS));
        assert!(checked.due(0));
        assert!(Checked::default().due(5));
    }

    #[test]
    fn a_check_for_another_install_is_forgotten() {
        let package = Checked { at_ms: 7, latest: latest(&releases(), Some(Platform::LinuxDeb)), dismissed: None };
        assert_eq!(package.clone().for_platform(Some(Platform::LinuxDeb)), package);
        let moved = package.for_platform(Some(Platform::LinuxAppImage));
        assert_eq!((moved.at_ms, moved.latest), (0, None));
        let bare = Checked { at_ms: 7, latest: latest(&releases(), None), dismissed: None };
        assert_eq!(bare.clone().for_platform(Some(Platform::LinuxAppImage)), bare);
    }

    #[test]
    fn the_cache_round_trips() {
        let checked = Checked {
            at_ms: 42,
            latest: latest(&releases(), Some(Platform::WindowsX86_64)),
            dismissed: Some("0.2.0".into()),
        };
        assert_eq!(Checked::from_json(&checked.to_json()), Some(checked));
        let empty = Checked::default();
        assert_eq!(Checked::from_json(&empty.to_json()), Some(empty));
        assert_eq!(Checked::from_json("not json"), None);
    }
}
