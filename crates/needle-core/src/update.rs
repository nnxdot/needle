//! Updates: ask needle.nnx.fyi for Needle's latest release, and install a newer one after
//! checking the download against the release's SHA-256 list. Each system takes only its own
//! kind of download: the installer on Windows; on Linux the .deb or .rpm, for the package
//! system that installed Needle and this computer's processor.
//!
//! The SHA-256 list itself must be signed (`SHA256SUMS.txt.sig`) with SLH-DSA-SHA2-256s
//! (FIPS 205, a hash-based signature, safe against quantum computers), by a key compiled into
//! Needle ([`UPDATE_KEYS`]). The signature covers the list's exact bytes, and the list names
//! each file with its version, so an old signed release cannot pass for a new one. Only
//! releases up to [`LAST_UNSIGNED`] may come without a signature. See UPDATE-SIGNING.md.
use anyhow::{Context, Result, bail};
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

/// Describes the latest release in the shape of a GitHub release (`tag_name`, `assets`).
pub const LATEST: &str = "https://needle.nnx.fyi/latest.json";
/// A release for macOS alone (the other systems stay on `LATEST`'s version); asked first on
/// macOS.
pub const LATEST_MACOS: &str = "https://needle.nnx.fyi/latest-macos.json";
/// A release for Android alone, in the same way; asked first on Android.
pub const LATEST_ANDROID: &str = "https://needle.nnx.fyi/latest-android.json";

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: String,
    pub page: String,
    /// The download Needle installs by itself; `None` when this copy of Needle was not
    /// installed in a way it can update (then the download page is offered).
    pub package: Option<Package>,
    pub installer: String,
    pub installer_url: String,
    /// The release's SHA256SUMS.txt, if it has one.
    pub checksums_url: Option<String>,
    /// Its signature, `SHA256SUMS.txt.sig`, when the release lists it (else it is looked for
    /// next to the list).
    pub signature_url: Option<String>,
}

/// How this copy of Needle was installed, which decides what it downloads to update.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Package {
    /// Windows: `Needle-Setup-<version>.exe`.
    WindowsInstaller,
    /// Debian, Ubuntu, Mint: `needle_<version>_amd64.deb` (or `_arm64`).
    Deb,
    /// Fedora, openSUSE: `needle-<version>-1.x86_64.rpm` (or `.aarch64`).
    Rpm,
    /// macOS, Apple silicon: `Needle-<version>-macos.dmg`, holding `Needle.app`.
    MacApp,
    /// Android: `Needle-<version>-android.apk` (64-bit Arm and x86-64), which Android's
    /// installer puts in; on a 32-bit phone or TV, `Needle-<version>-android-armv7-release.apk`.
    AndroidApk,
}

impl Package {
    /// Whether `name` is this kind of download of Needle `version` for a computer with `arch`
    /// (as in `std::env::consts::ARCH`). Only Needle's own file for exactly this version
    /// fits, so an older or unrelated package in a release is never taken.
    fn fits(self, name: &str, version: &str, arch: &str) -> bool {
        let name = name.to_lowercase();
        match self {
            Self::WindowsInstaller => name == format!("needle-setup-{version}.exe"),
            Self::Deb => {
                let arch = match arch {
                    "x86_64" => "amd64",
                    "aarch64" => "arm64",
                    other => other,
                };
                name == format!("needle_{version}_{arch}.deb")
            }
            Self::Rpm => {
                name.starts_with(&format!("needle-{version}-"))
                    && name.ends_with(&format!(".{arch}.rpm"))
            }
            Self::MacApp => arch == "aarch64" && name == format!("needle-{version}-macos.dmg"),
            Self::AndroidApk if arch == "arm" => {
                name == format!("needle-{version}-android-armv7-release.apk")
            }
            Self::AndroidApk => name == format!("needle-{version}-android.apk"),
        }
    }
}

/// How this copy of Needle was installed: `None` for a copy run from a folder (or a build
/// from source), which Needle does not update by itself.
pub fn installed_package() -> Option<Package> {
    #[cfg(windows)]
    {
        Some(Package::WindowsInstaller)
    }
    #[cfg(target_os = "linux")]
    {
        static FOUND: std::sync::OnceLock<Option<Package>> = std::sync::OnceLock::new();
        *FOUND.get_or_init(|| {
            let exe = std::env::current_exe().ok()?.canonicalize().ok()?;
            let owns = |program: &str, flag: &str| {
                let Some(program) = system_tool(program) else {
                    return false;
                };
                std::process::Command::new(program)
                    .arg(flag)
                    .arg(&exe)
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .status()
                    .is_ok_and(|s| s.success())
            };
            if owns("dpkg-query", "-S") {
                Some(Package::Deb)
            } else if owns("rpm", "-qf") {
                Some(Package::Rpm)
            } else {
                None
            }
        })
    }
    // macOS: an app bundle this user can replace (in Applications, as the disk image and the
    // install script put it).
    #[cfg(target_os = "macos")]
    {
        mac_bundle().map(|_| Package::MacApp)
    }
    #[cfg(target_os = "android")]
    {
        Some(Package::AndroidApk)
    }
    #[cfg(not(any(
        windows,
        target_os = "linux",
        target_os = "macos",
        target_os = "android"
    )))]
    {
        None
    }
}

/// The `.app` folder this Needle runs from, when this user can replace it.
#[cfg(target_os = "macos")]
fn mac_bundle() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?.canonicalize().ok()?;
    // <bundle>.app/Contents/MacOS/Needle
    let bundle = exe.parent()?.parent()?.parent()?;
    let folder = bundle.parent()?;
    let writable = |path: &Path| {
        use std::os::unix::ffi::OsStrExt;
        let Ok(text) = std::ffi::CString::new(path.as_os_str().as_bytes()) else {
            return false;
        };
        // SAFETY: a valid C string for the path.
        unsafe { libc::access(text.as_ptr(), libc::W_OK) == 0 }
    };
    (bundle.extension().is_some_and(|e| e == "app") && writable(bundle) && writable(folder))
        .then(|| bundle.to_path_buf())
}

fn parts(version: &str) -> Vec<u64> {
    version
        .trim_start_matches(['v', 'V'])
        .split(['.', '-', '+'])
        .map_while(|p| p.parse().ok())
        .collect()
}

/// Whether `tag` is a later version than `current` ("v1.2.0" > "1.1.9").
pub fn newer(current: &str, tag: &str) -> bool {
    let (mut a, mut b) = (parts(current), parts(tag));
    let length = a.len().max(b.len());
    a.resize(length, 0);
    b.resize(length, 0);
    b > a
}

/// The release, if it is newer than `current`, with the download for `package` on `arch`.
/// With no package (or none for it in this release) it is offered for the download page.
pub(crate) fn from_json(
    current: &str,
    release: &Value,
    package: Option<Package>,
    arch: &str,
) -> Option<Release> {
    if release["draft"].as_bool() == Some(true) || release["prerelease"].as_bool() == Some(true) {
        return None;
    }
    let tag = release["tag_name"].as_str()?;
    if !newer(current, tag) {
        return None;
    }
    let assets = release["assets"].as_array()?;
    let url = |a: &Value| a["browser_download_url"].as_str().map(str::to_string);
    let version = tag.trim_start_matches(['v', 'V']).to_lowercase();
    let found = package.and_then(|package| {
        let asset = assets.iter().find(|a| {
            a["name"]
                .as_str()
                .is_some_and(|name| package.fits(name, &version, arch))
        })?;
        Some((package, asset["name"].as_str()?.to_string(), url(asset)?))
    });
    let (package, installer, installer_url) = match found {
        Some((package, name, link)) => (Some(package), name, link),
        None => (None, String::new(), String::new()),
    };
    Some(Release {
        version: tag.trim_start_matches(['v', 'V']).to_string(),
        page: release["html_url"].as_str().unwrap_or_default().to_string(),
        package,
        installer,
        installer_url,
        checksums_url: assets
            .iter()
            .find(|a| a["name"].as_str() == Some("SHA256SUMS.txt"))
            .and_then(url),
        signature_url: assets
            .iter()
            .find(|a| a["name"].as_str() == Some(SIGNATURE_FILE))
            .and_then(url),
    })
}

/// Ask needle.nnx.fyi whether a newer Needle is out. Sends nothing but the request itself.
/// On macOS and Android a release for that system alone is asked about first.
pub fn check(current: &str) -> Result<Option<Release>> {
    #[cfg(target_os = "ios")]
    return check_iphone(current);
    #[allow(unreachable_code)]
    let own = if cfg!(target_os = "macos") {
        Some(LATEST_MACOS)
    } else if cfg!(target_os = "android") {
        Some(LATEST_ANDROID)
    } else {
        None
    };
    if let Some(url) = own
        && let Ok(Some(release)) = check_at(url, current)
    {
        return Ok(Some(release));
    }
    check_at(LATEST, current)
}

/// The iPhone's newest build, from the SideStore source that lists it (the computer's releases
/// are not the phone's).
pub const LATEST_IPHONE: &str = "https://needle.nnx.fyi/sidestore.json";

#[cfg_attr(not(target_os = "ios"), allow(dead_code))]
fn check_iphone(current: &str) -> Result<Option<Release>> {
    let source: Value = crate::integrations::client()?
        .get(LATEST_IPHONE)
        .send()?
        .error_for_status()?
        .json()?;
    let app = &source["apps"][0];
    let version = app["versions"][0]["version"]
        .as_str()
        .or_else(|| app["version"].as_str())
        .unwrap_or_default();
    Ok(
        (!version.is_empty() && newer(current, version)).then(|| Release {
            version: version.trim_start_matches('v').to_string(),
            page: "https://needle.nnx.fyi/#download".into(),
            package: None,
            installer: String::new(),
            installer_url: String::new(),
            checksums_url: None,
            signature_url: None,
        }),
    )
}

fn check_at(url: &str, current: &str) -> Result<Option<Release>> {
    let latest: Value = crate::integrations::client()?
        .get(url)
        .send()?
        .error_for_status()?
        .json()?;
    Ok(from_json(
        current,
        &latest,
        installed_package(),
        std::env::consts::ARCH,
    ))
}

/// The public keys that sign Needle's releases: SLH-DSA-SHA2-256s, 64 bytes each, in hex.
/// The release key goes here before the first signed release (`needle-sign public` prints the
/// line); see UPDATE-SIGNING.md. With none, no release after [`LAST_UNSIGNED`] installs.
pub const UPDATE_KEYS: &[&str] = &[
    // eead207649fe65a1, made 2026-12-03 for 2.1.1.
    "58401a3ebd65f8de3c37700b0b14e8b7b1ae56591935fdc98802e2e0928dee045f1e97fe809986c15145f4fbade5d9fa239c6506265ce90cfc7102e7313fd074",
];

/// The signature's file name, next to SHA256SUMS.txt.
pub const SIGNATURE_FILE: &str = "SHA256SUMS.txt.sig";
/// The last version that was released without a signature: only it and older ones may still
/// install unsigned (none newer than the running Needle is ever offered, so in practice every
/// update from here on is signed).
pub const LAST_UNSIGNED: &str = "2.1.0";
/// FIPS 205's context string for these signatures, so they can never pass for a signature
/// on anything else made with the same key.
pub const SIGNATURE_CONTEXT: &[u8] = b"needle.nnx.fyi SHA256SUMS.txt v1";
const SIGNATURE_HEADER: &str = "Needle update signature";
const SIGNATURE_ALGORITHM: &str = "SLH-DSA-SHA2-256s";

pub use fips205::slh_dsa_sha2_256s::{PK_LEN as UPDATE_KEY_LEN, SIG_LEN as SIGNATURE_LEN};

/// A short name for a public key: the first 8 bytes of its SHA-256, in hex.
pub fn key_id(public: &[u8]) -> String {
    let digest = Sha256::digest(public);
    digest[..8].iter().map(|b| format!("{b:02x}")).collect()
}

/// The text of a signature file: a header, the algorithm, the key's short name, and the
/// signature in base64.
pub fn signature_text(public: &[u8], signature: &[u8]) -> String {
    use base64::Engine;
    format!(
        "{SIGNATURE_HEADER}\nalgorithm: {SIGNATURE_ALGORITHM}\nkey: {}\nsignature: {}\n",
        key_id(public),
        base64::engine::general_purpose::STANDARD.encode(signature)
    )
}

fn hex_bytes(text: &str) -> Option<Vec<u8>> {
    let text = text.trim();
    if !text.len().is_multiple_of(2) {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(text.get(i..i + 2)?, 16).ok())
        .collect()
}

/// The keys in `UPDATE_KEYS` form, skipping any that are not 64 bytes of hex.
pub fn parse_keys(keys: &[&str]) -> Vec<[u8; UPDATE_KEY_LEN]> {
    keys.iter()
        .filter_map(|k| hex_bytes(k)?.try_into().ok())
        .collect()
}

/// Whether `signature` (a signature file's text) is a valid signature by one of `keys` on the
/// exact bytes of `list`.
pub fn verify_list(list: &[u8], signature: &[u8], keys: &[[u8; UPDATE_KEY_LEN]]) -> Result<()> {
    use base64::Engine;
    use fips205::traits::{SerDes, Verifier};
    let invalid = || anyhow::anyhow!("The update's signature is not valid.");
    let text = std::str::from_utf8(signature).map_err(|_| invalid())?;
    let mut lines = text.lines();
    if lines.next().map(str::trim) != Some(SIGNATURE_HEADER) {
        return Err(invalid());
    }
    let (mut algorithm, mut id, mut encoded) = (None, None, None);
    for line in lines {
        match line.split_once(':') {
            Some(("algorithm", v)) => algorithm = Some(v.trim()),
            Some(("key", v)) => id = Some(v.trim()),
            Some(("signature", v)) => encoded = Some(v.trim()),
            _ if line.trim().is_empty() => {}
            _ => return Err(invalid()),
        }
    }
    if algorithm != Some(SIGNATURE_ALGORITHM) {
        return Err(invalid());
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(encoded.ok_or_else(invalid)?)
        .map_err(|_| invalid())?;
    let bytes: [u8; SIGNATURE_LEN] = bytes.try_into().map_err(|_| invalid())?;
    let id = id.ok_or_else(invalid)?;
    let key = keys
        .iter()
        .find(|k| key_id(&k[..]) == id)
        .context("The update is signed with a key this Needle does not know.")?;
    let key = fips205::slh_dsa_sha2_256s::PublicKey::try_from_bytes(*key).map_err(|_| invalid())?;
    if key.verify(list, &bytes, SIGNATURE_CONTEXT) {
        Ok(())
    } else {
        Err(invalid())
    }
}

/// Whether the list for Needle `version` may be used: a signature, when there is one, must be
/// valid; without one, only up to [`LAST_UNSIGNED`].
pub fn check_list(
    version: &str,
    list: &[u8],
    signature: Option<&[u8]>,
    keys: &[[u8; UPDATE_KEY_LEN]],
) -> Result<()> {
    match signature {
        Some(signature) => verify_list(list, signature, keys)
            .context("Needle will not install this update. Download it from needle.nnx.fyi instead."),
        None if !newer(LAST_UNSIGNED, version) => Ok(()),
        None => bail!(
            "This update has no signature, so Needle will not install it. Download it from needle.nnx.fyi instead."
        ),
    }
}

/// How many `<sha256 hex>  <name>` lines a SHA256SUMS list has.
pub fn expected_hash_count(list: &[u8]) -> usize {
    String::from_utf8_lossy(list)
        .lines()
        .filter(|line| {
            line.split_once(char::is_whitespace).is_some_and(|(hash, _)| {
                hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit())
            })
        })
        .count()
}

/// The expected hash for `name` in a SHA256SUMS list (`<hash>  <name>` per line).
pub(crate) fn expected_hash(list: &str, name: &str) -> Option<String> {
    list.lines().find_map(|line| {
        let (hash, file) = line.split_once(char::is_whitespace)?;
        (file.trim().trim_start_matches('*') == name).then(|| hash.trim().to_lowercase())
    })
}

pub(crate) fn sha256_file(path: &Path) -> Result<String> {
    let mut hasher = Sha256::new();
    let mut file = std::fs::File::open(path)?;
    std::io::copy(&mut file, &mut hasher)?;
    Ok(format!("{:x}", hasher.finalize()))
}

/// How far an update has got, for a progress bar: `stage` is "" (none running), "list" (the
/// checksum list), "download", "check" (the checksum), or "install"; `done` and `total` count
/// the installer's bytes (`total` 0 when the server did not say).
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Progress {
    pub stage: String,
    pub done: u64,
    pub total: u64,
}

static PROGRESS: std::sync::Mutex<Progress> = std::sync::Mutex::new(Progress {
    stage: String::new(),
    done: 0,
    total: 0,
});

/// How far the update running now has got.
pub fn progress() -> Progress {
    PROGRESS.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

fn set_progress(stage: &str, done: u64, total: u64) {
    let mut p = PROGRESS.lock().unwrap_or_else(|e| e.into_inner());
    p.stage = stage.into();
    p.done = done;
    p.total = total;
}

/// Download the installer into a new folder of its own inside `directory` (the system's
/// temporary folder) and check it. The release must list a checksum for it; an unchecked
/// installer is never run. The folder is made fresh, with a random name, readable and
/// writable by this user only, so no one else can swap the file before it is installed.
pub fn download(release: &Release, directory: &Path) -> Result<PathBuf> {
    download_checked(release, directory, &parse_keys(UPDATE_KEYS))
}

/// [`download`], with the list's signature checked against `keys`.
fn download_checked(
    release: &Release,
    directory: &Path,
    keys: &[[u8; UPDATE_KEY_LEN]],
) -> Result<PathBuf> {
    if release.package.is_none() {
        bail!(
            "This copy of Needle cannot update itself. Download the new version from the release page."
        );
    }
    set_progress("list", 0, 0);
    let client = crate::integrations::client()?;
    let list_url = release.checksums_url.as_ref().context("This release has no checksum list, so Needle will not install it by itself. Download it from the release page instead.")?;
    let list = client.get(list_url).send()?.error_for_status()?.bytes()?;
    // The signature, from the release's own list or next to SHA256SUMS.txt. Not there (404)
    // is no signature; any other failure stops the update.
    let signature_url = release
        .signature_url
        .clone()
        .unwrap_or_else(|| format!("{list_url}.sig"));
    let answer = client.get(&signature_url).send()?;
    let signature = if answer.status() == reqwest::StatusCode::NOT_FOUND {
        None
    } else {
        Some(answer.error_for_status()?.bytes()?)
    };
    if let Err(error) = check_list(&release.version, &list, signature.as_deref(), keys) {
        set_progress("", 0, 0);
        return Err(error);
    }
    let list = String::from_utf8_lossy(&list);
    let expected = expected_hash(&list, &release.installer)
        .context("The checksum list does not include the installer.")?;
    let folder = private_folder(directory)?;
    let fetch = || -> Result<PathBuf> {
        let path = folder.join(&release.installer);
        let mut response = crate::tls::client_builder()
            .timeout(std::time::Duration::from_secs(600))
            .build()?
            .get(&release.installer_url)
            .send()?
            .error_for_status()?;
        let total = response.content_length().unwrap_or(0);
        set_progress("download", 0, total);
        let mut file = std::fs::File::create(&path)?;
        let mut done = 0u64;
        let mut chunk = vec![0u8; 64 * 1024];
        loop {
            let n = std::io::Read::read(&mut response, &mut chunk)?;
            if n == 0 {
                break;
            }
            std::io::Write::write_all(&mut file, &chunk[..n])?;
            done += n as u64;
            set_progress("download", done, total);
        }
        drop(file);
        set_progress("check", done, total);
        let actual = sha256_file(&path)?;
        if actual != expected {
            let _ = std::fs::remove_file(&path);
            bail!("The download did not match its checksum, so it was deleted.");
        }
        Ok(path)
    };
    // A failed download leaves nothing behind.
    let fetched = fetch();
    if fetched.is_err() {
        let _ = std::fs::remove_dir_all(&folder);
        set_progress("", 0, 0);
    }
    fetched
}

/// A new folder inside `parent` that only this user can use. It must not exist yet, so a
/// folder (or link) someone else put there in advance is never used.
fn private_folder(parent: &Path) -> Result<PathBuf> {
    let folder = parent.join(format!("needle-update-{}", uuid::Uuid::new_v4().simple()));
    #[cfg(unix)]
    let builder = {
        use std::os::unix::fs::DirBuilderExt;
        let mut builder = std::fs::DirBuilder::new();
        builder.mode(0o700);
        builder
    };
    #[cfg(not(unix))]
    let builder = std::fs::DirBuilder::new();
    builder.create(&folder).with_context(|| {
        format!(
            "Could not make a folder for the update in {}",
            parent.display()
        )
    })?;
    Ok(folder)
}

/// A system program by its full path, from the places the system keeps its own tools, so a
/// program of the same name elsewhere on `PATH` is never run instead.
#[cfg(unix)]
fn system_tool(name: &str) -> Option<PathBuf> {
    ["/usr/bin", "/bin", "/usr/sbin", "/sbin"]
        .iter()
        .map(|dir| Path::new(dir).join(name))
        .find(|path| path.is_file())
}

/// Install the checked download. On Windows the installer runs quietly: it closes Needle,
/// updates it, and starts it again. On Linux the system's package tool installs it, after
/// the system asks for the password; once that worked, Needle starts again a moment after it
/// closes. When the password is not given, nothing changes.
pub fn install(release: &Release, installer: &Path) -> Result<()> {
    set_progress("install", 0, 0);
    match release.package {
        Some(Package::WindowsInstaller) => {
            std::process::Command::new(installer)
                .args([
                    "/SILENT",
                    "/SUPPRESSMSGBOXES",
                    "/NORESTART",
                    "/CLOSEAPPLICATIONS",
                ])
                .spawn()
                .map_err(|error| {
                    // The installer did not start: its folder goes. When it did, it runs from
                    // there, and Windows clears its temporary folder.
                    if let Some(folder) = installer.parent() {
                        let _ = std::fs::remove_dir_all(folder);
                    }
                    anyhow::anyhow!("Could not start the installer: {error}")
                })?;
            Ok(())
        }
        #[cfg(unix)]
        Some(Package::Deb | Package::Rpm) => {
            // Once the package tool is done (or the password was not given), the downloaded
            // package and its folder go, so tried updates do not pile up.
            let installed = install_linux(release, installer);
            if let Some(folder) = installer.parent() {
                let _ = std::fs::remove_dir_all(folder);
            }
            installed
        }
        #[cfg(not(unix))]
        Some(Package::Deb | Package::Rpm) => bail!("Linux packages install only on Linux."),
        #[cfg(target_os = "macos")]
        Some(Package::MacApp) => {
            let installed = install_mac(installer);
            if let Some(folder) = installer.parent() {
                let _ = std::fs::remove_dir_all(folder);
            }
            installed
        }
        #[cfg(not(target_os = "macos"))]
        Some(Package::MacApp) => bail!("The macOS app installs only on macOS."),
        // The app hands the checked file to Android's installer, which asks the person.
        Some(Package::AndroidApk) => bail!("Android's installer puts the app in."),
        None => bail!("This copy of Needle cannot update itself."),
    }
}

#[cfg(unix)]
fn install_linux(release: &Release, package: &Path) -> Result<()> {
    let tool = |name: &str| system_tool(name).map(|p| p.to_string_lossy().to_string());
    let package = package.to_string_lossy().to_string();
    let command: Vec<String> = match (
        release.package,
        tool("apt-get"),
        tool("dnf"),
        tool("zypper"),
    ) {
        (Some(Package::Deb), Some(apt), _, _) => {
            vec![
                apt,
                "install".into(),
                "-y".into(),
                "--allow-downgrades".into(),
                package,
            ]
        }
        (Some(Package::Rpm), _, Some(dnf), _) => vec![dnf, "install".into(), "-y".into(), package],
        (Some(Package::Rpm), _, None, Some(zypper)) => vec![
            zypper,
            "--non-interactive".into(),
            "install".into(),
            "--allow-unsigned-rpm".into(),
            package,
        ],
        _ => bail!("No package tool was found to install the update with."),
    };
    let Some(pkexec) = system_tool("pkexec") else {
        bail!(
            "Installing needs pkexec (polkit), which this system does not have. Install the update from the release page instead."
        );
    };
    let status = std::process::Command::new(pkexec)
        .args(&command)
        .status()
        .context("Could not start pkexec")?;
    if !status.success() {
        bail!(
            "The update was not installed (the password was not given, or the package tool stopped)."
        );
    }
    // Start the new Needle once this one has closed, so it does not find this one running.
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::process::Command::new("/bin/sh")
            .args(["-c", "sleep 1; exec \"$0\""])
            .arg(exe.to_string_lossy().trim_end_matches(" (deleted)"))
            .spawn();
    }
    Ok(())
}

/// Swaps the running `Needle.app` for the one in the checked disk image: the new copy goes
/// next to the old one first, so a failure leaves the old one as it was. Needle starts again
/// a moment after it closes.
#[cfg(target_os = "macos")]
fn install_mac(image: &Path) -> Result<()> {
    let bundle = mac_bundle().context("Needle's app folder cannot be replaced by this user.")?;
    replace_bundle(image, &bundle)?;
    // Start the new Needle once this one has closed (up to 30 s), so `open` does not just
    // bring this one to the front.
    let _ = std::process::Command::new("/bin/sh")
        .args([
            "-c",
            "i=0; while kill -0 \"$1\" 2>/dev/null && [ $i -lt 150 ]; do sleep 0.2; i=$((i+1)); done; exec /usr/bin/open \"$0\"",
        ])
        .arg(&bundle)
        .arg(std::process::id().to_string())
        .spawn();
    Ok(())
}

/// Puts the `Needle.app` from the disk image `image` in place of `bundle`.
#[cfg(target_os = "macos")]
fn replace_bundle(image: &Path, bundle: &Path) -> Result<()> {
    let tool = |name: &str| system_tool(name).with_context(|| format!("{name} is missing"));
    let run = |program: &Path, args: &[&std::ffi::OsStr]| -> Result<()> {
        let status = std::process::Command::new(program)
            .args(args)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .with_context(|| format!("Could not start {}", program.display()))?;
        if !status.success() {
            bail!("{} stopped with {status}", program.display());
        }
        Ok(())
    };
    let hdiutil = tool("hdiutil")?;
    let mount = image.with_extension("mounted");
    std::fs::create_dir(&mount)?;
    let bundle = bundle.to_path_buf();
    run(
        &hdiutil,
        &[
            "attach".as_ref(),
            "-nobrowse".as_ref(),
            "-readonly".as_ref(),
            "-noautoopen".as_ref(),
            "-mountpoint".as_ref(),
            mount.as_os_str(),
            image.as_os_str(),
        ],
    )
    .context("Could not open the disk image")?;
    // Names of the update's own, never there before, so nothing else beside the app is touched.
    let unique = uuid::Uuid::new_v4().simple();
    let fresh = bundle.with_file_name(format!(".Needle-update-{unique}.app"));
    let copied = run(
        &tool("ditto")?,
        &[mount.join("Needle.app").as_os_str(), fresh.as_os_str()],
    );
    let _ = run(
        &hdiutil,
        &["detach".as_ref(), "-quiet".as_ref(), mount.as_os_str()],
    );
    if let Err(error) = copied {
        let _ = std::fs::remove_dir_all(&fresh);
        return Err(error.context("Could not copy the new Needle"));
    }
    if let Err(error) = check_signer(&fresh) {
        let _ = std::fs::remove_dir_all(&fresh);
        return Err(error);
    }
    // The two are swapped in one step, so an update stopped at any moment leaves a Needle.app
    // that opens. A running program is not disturbed when its folder moves.
    if let Err(error) = swap(&fresh, &bundle) {
        let _ = std::fs::remove_dir_all(&fresh);
        return Err(error.context("Could not put the new Needle in place"));
    }
    // The old copy is where the new one was.
    let _ = std::fs::remove_dir_all(&fresh);
    let _ = std::fs::remove_dir(&mount);
    Ok(())
}

/// Checks that the new Needle.app is signed with the same key as this one (builds signed with
/// Needle's own key carry its certificate's SHA-1, set at build time in `NEEDLE_MAC_SIGNER`;
/// builds signed ad hoc have none and skip the check). A matching checksum alone only shows
/// the download is the file published.
#[cfg(target_os = "macos")]
fn check_signer(app: &Path) -> Result<()> {
    let Some(pin) = option_env!("NEEDLE_MAC_SIGNER")
        .map(str::trim)
        .filter(|p| !p.is_empty())
    else {
        return Ok(());
    };
    let codesign = system_tool("codesign").context("codesign is missing")?;
    let requirement = format!("-R=identifier \"fyi.nnx.Needle\" and certificate leaf = H\"{pin}\"");
    let status = std::process::Command::new(codesign)
        .args(["--verify", "--deep", "--strict", &requirement])
        .arg(app)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .context("Could not start codesign")?;
    if !status.success() {
        bail!("The update is not signed by Needle, so it was not installed.");
    }
    Ok(())
}

/// Swaps two folders in one step (APFS and HFS+ can).
#[cfg(target_os = "macos")]
fn swap(a: &Path, b: &Path) -> Result<()> {
    use std::os::unix::ffi::OsStrExt;
    let a = std::ffi::CString::new(a.as_os_str().as_bytes())?;
    let b = std::ffi::CString::new(b.as_os_str().as_bytes())?;
    // SAFETY: two valid C strings for the paths.
    if unsafe { libc::renamex_np(a.as_ptr(), b.as_ptr(), libc::RENAME_SWAP) } != 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    // A test key and lists it signed (see tests/update/README.md). Never in UPDATE_KEYS.
    const LIST: &[u8] = include_bytes!("../tests/update/SHA256SUMS.txt");
    const SIGNATURE: &[u8] = include_bytes!("../tests/update/SHA256SUMS.txt.sig");
    const OTHER_SIGNATURE: &[u8] = include_bytes!("../tests/update/SHA256SUMS.txt.other.sig");
    const INSTALLER: &[u8] = include_bytes!("../tests/update/installer.txt");

    fn key(file: &str) -> [u8; UPDATE_KEY_LEN] {
        let text = std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/update").join(file),
        )
        .unwrap();
        parse_keys(&[text.lines().nth(1).unwrap()])[0]
    }

    #[test]
    fn a_good_signature_passes_and_anything_else_fails() {
        let test = key("test-key.public");
        let other = key("other-key.public");
        verify_list(LIST, SIGNATURE, &[test]).unwrap();
        // Among other keys too (a new key next to an old one).
        verify_list(LIST, SIGNATURE, &[other, test]).unwrap();
        // One byte of the list changed.
        let mut changed = LIST.to_vec();
        changed[3] ^= 1;
        assert!(verify_list(&changed, SIGNATURE, &[test]).is_err());
        // One more line in the list.
        let mut longer = LIST.to_vec();
        longer.extend_from_slice(b"00  evil.exe\n");
        assert!(verify_list(&longer, SIGNATURE, &[test]).is_err());
        // One character of the signature changed.
        let text = String::from_utf8(SIGNATURE.to_vec()).unwrap();
        let at = text.find("signature: ").unwrap() + 100;
        let mut bad = text.clone().into_bytes();
        bad[at] = if bad[at] == b'A' { b'B' } else { b'A' };
        assert!(verify_list(LIST, &bad, &[test]).is_err());
        // Cut short, or not a signature file at all.
        assert!(verify_list(LIST, &SIGNATURE[..SIGNATURE.len() / 2], &[test]).is_err());
        assert!(verify_list(LIST, b"hello", &[test]).is_err());
        assert!(verify_list(LIST, &[0xff, 0xfe], &[test]).is_err());
    }

    #[test]
    fn a_signature_by_another_key_fails() {
        let test = key("test-key.public");
        let other = key("other-key.public");
        let error = verify_list(LIST, OTHER_SIGNATURE, &[test]).unwrap_err();
        assert!(format!("{error:#}").contains("key this Needle does not know"));
        verify_list(LIST, OTHER_SIGNATURE, &[other]).unwrap();
        // The other key's signature with the test key's name on it.
        let relabelled = String::from_utf8(OTHER_SIGNATURE.to_vec())
            .unwrap()
            .replace(&key_id(&other), &key_id(&test));
        assert!(verify_list(LIST, relabelled.as_bytes(), &[test]).is_err());
        // No keys at all (a build before the release key is added).
        assert!(verify_list(LIST, SIGNATURE, &[]).is_err());
    }

    #[test]
    fn only_old_versions_may_come_unsigned() {
        let test = key("test-key.public");
        // Up to 2.1.0, a release without a signature still installs (nothing breaks today).
        check_list("2.1.0", LIST, None, &[test]).unwrap();
        check_list("v2.0.7", LIST, None, &[test]).unwrap();
        // From 2.1.1 on, it must be signed.
        for version in ["2.1.1", "2.1.2", "3.0.0"] {
            let error = check_list(version, LIST, None, &[test]).unwrap_err();
            assert!(format!("{error:#}").contains("no signature"), "{version}");
        }
        check_list("2.1.2", LIST, Some(SIGNATURE), &[test]).unwrap();
        // A signature, when there is one, must be good, for an old version too.
        assert!(check_list("2.1.0", b"other list", Some(SIGNATURE), &[test]).is_err());
        assert!(check_list("2.1.2", LIST, Some(OTHER_SIGNATURE), &[test]).is_err());
    }

    #[test]
    fn the_compiled_keys_are_all_whole_keys() {
        assert_eq!(parse_keys(UPDATE_KEYS).len(), UPDATE_KEYS.len());
        // The test key is never one of them.
        assert!(!parse_keys(UPDATE_KEYS).contains(&key("test-key.public")));
        assert_eq!(expected_hash_count(LIST), 2);
    }

    /// The whole download: a signed release installs; an unsigned new one is refused and
    /// leaves nothing; an unsigned old one still installs.
    #[test]
    fn a_download_needs_a_signed_list() {
        use std::io::{BufRead, BufReader, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let mut line = String::new();
                BufReader::new(&stream).read_line(&mut line).unwrap();
                let path = line.split_whitespace().nth(1).unwrap_or_default().to_string();
                let (status, body): (&str, &[u8]) = match path.as_str() {
                    "/signed/SHA256SUMS.txt" | "/unsigned/SHA256SUMS.txt" => ("200 OK", LIST),
                    "/signed/SHA256SUMS.txt.sig" => ("200 OK", SIGNATURE),
                    p if p.ends_with("Needle-Setup-2.1.2.exe") => ("200 OK", INSTALLER),
                    _ => ("404 Not Found", b"no"),
                };
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(body);
            }
        });
        let release = |folder: &str, version: &str| Release {
            version: version.into(),
            page: String::new(),
            package: Some(Package::WindowsInstaller),
            installer: "Needle-Setup-2.1.2.exe".into(),
            installer_url: format!("http://127.0.0.1:{port}/{folder}/Needle-Setup-2.1.2.exe"),
            checksums_url: Some(format!("http://127.0.0.1:{port}/{folder}/SHA256SUMS.txt")),
            signature_url: None,
        };
        let test = key("test-key.public");
        let dir = tempfile::tempdir().unwrap();
        let file = download_checked(&release("signed", "2.1.2"), dir.path(), &[test]).unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), INSTALLER);
        std::fs::remove_dir_all(file.parent().unwrap()).unwrap();
        // The same, signed, with a key this Needle does not trust.
        let other = key("other-key.public");
        assert!(download_checked(&release("signed", "2.1.2"), dir.path(), &[other]).is_err());
        let error = download_checked(&release("unsigned", "2.1.2"), dir.path(), &[test]).unwrap_err();
        assert!(format!("{error:#}").contains("no signature"));
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0, "nothing left behind");
        // An old release (the list names 2.1.2's file, but the version is what counts here).
        download_checked(&release("unsigned", "2.1.0"), dir.path(), &[test]).unwrap();
    }

    #[test]
    fn compares_versions() {
        assert!(newer("0.9.1", "v1.0.0"));
        assert!(newer("1.0.0", "1.0.1"));
        assert!(newer("1.0", "1.0.1"));
        assert!(!newer("1.0.0", "v1.0.0"));
        assert!(!newer("1.2.0", "1.1.9"));
        assert!(!newer("1.0.0", "nightly"));
    }

    #[test]
    fn each_system_takes_only_its_own_download() {
        let json: Value = serde_json::from_str(
            r#"{"tag_name":"v1.5.0","html_url":"https://needle.nnx.fyi/","assets":[
                {"name":"Needle-Setup-1.5.0.exe","browser_download_url":"https://d/setup"},
                {"name":"Needle-1.5.0-windows-x64.zip","browser_download_url":"https://d/zip"},
                {"name":"needle_1.5.0_amd64.deb","browser_download_url":"https://d/deb"},
                {"name":"needle_1.5.0_arm64.deb","browser_download_url":"https://d/deb-arm"},
                {"name":"needle-1.5.0-1.x86_64.rpm","browser_download_url":"https://d/rpm"},
                {"name":"Needle-1.5.0-macos.dmg","browser_download_url":"https://d/dmg"},
                {"name":"Needle-1.5.0-android.apk","browser_download_url":"https://d/apk"},
                {"name":"Needle-1.5.0-android-armv7-release.apk","browser_download_url":"https://d/apk-32"},
                {"name":"SHA256SUMS.txt","browser_download_url":"https://d/sums"}]}"#,
        )
        .unwrap();
        let pick = |package, arch| {
            from_json("1.4.3", &json, package, arch).map(|r| (r.package, r.installer_url))
        };
        assert_eq!(
            pick(Some(Package::WindowsInstaller), "x86_64"),
            Some((Some(Package::WindowsInstaller), "https://d/setup".into()))
        );
        assert_eq!(
            pick(Some(Package::Deb), "x86_64"),
            Some((Some(Package::Deb), "https://d/deb".into()))
        );
        assert_eq!(
            pick(Some(Package::Deb), "aarch64"),
            Some((Some(Package::Deb), "https://d/deb-arm".into()))
        );
        assert_eq!(
            pick(Some(Package::Rpm), "x86_64"),
            Some((Some(Package::Rpm), "https://d/rpm".into()))
        );
        // No .rpm for ARM in this release, and a copy run from a folder: the download page.
        assert_eq!(
            pick(Some(Package::Rpm), "aarch64"),
            Some((None, String::new()))
        );
        assert_eq!(pick(None, "x86_64"), Some((None, String::new())));
        // The Mac app is for Apple silicon only.
        assert_eq!(
            pick(Some(Package::MacApp), "aarch64"),
            Some((Some(Package::MacApp), "https://d/dmg".into()))
        );
        assert_eq!(
            pick(Some(Package::MacApp), "x86_64"),
            Some((None, String::new()))
        );
        // One Android app for 64-bit processors, and its own for 32-bit Arm (TVs, mostly).
        assert_eq!(
            pick(Some(Package::AndroidApk), "aarch64"),
            Some((Some(Package::AndroidApk), "https://d/apk".into()))
        );
        assert_eq!(
            pick(Some(Package::AndroidApk), "x86_64"),
            Some((Some(Package::AndroidApk), "https://d/apk".into()))
        );
        assert_eq!(
            pick(Some(Package::AndroidApk), "arm"),
            Some((Some(Package::AndroidApk), "https://d/apk-32".into()))
        );
        // An older or unrelated package in the release is never taken.
        let odd: Value = serde_json::from_str(
            r#"{"tag_name":"v1.5.0","assets":[
                {"name":"needle_1.4.3_amd64.deb","browser_download_url":"https://d/old"},
                {"name":"other_1.5.0_amd64.deb","browser_download_url":"https://d/other"}]}"#,
        )
        .unwrap();
        let release = from_json("1.4.3", &odd, Some(Package::Deb), "x86_64").unwrap();
        assert_eq!(release.package, None);
        // A release with only Windows downloads never hands Linux the installer.
        let windows_only: Value = serde_json::from_str(
            r#"{"tag_name":"v1.5.0","assets":[{"name":"Needle-Setup-1.5.0.exe","browser_download_url":"https://d/setup"}]}"#,
        )
        .unwrap();
        let release = from_json("1.4.3", &windows_only, Some(Package::Deb), "x86_64").unwrap();
        assert_eq!(release.package, None);
        assert!(release.installer_url.is_empty());
    }

    /// macOS: an update swaps the app for the one in the disk image, and leaves nothing else.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_mac_update_replaces_the_app_from_the_disk_image() {
        let dir = tempfile::tempdir().unwrap();
        let make = |root: &Path, text: &str| {
            let macos = root.join("Needle.app/Contents/MacOS");
            std::fs::create_dir_all(&macos).unwrap();
            std::fs::write(macos.join("Needle"), text).unwrap();
        };
        let source = dir.path().join("source");
        make(&source, "new");
        let image = dir.path().join("update/Needle-9.9.9-macos.dmg");
        std::fs::create_dir_all(image.parent().unwrap()).unwrap();
        let made = std::process::Command::new("/usr/bin/hdiutil")
            .args([
                "create",
                "-quiet",
                "-fs",
                "HFS+",
                "-format",
                "UDZO",
                "-srcfolder",
            ])
            .arg(&source)
            .arg(&image)
            .status()
            .unwrap();
        assert!(made.success());
        let apps = dir.path().join("Applications");
        make(&apps, "old");
        replace_bundle(&image, &apps.join("Needle.app")).unwrap();
        let installed = std::fs::read_to_string(apps.join("Needle.app/Contents/MacOS/Needle"));
        assert_eq!(installed.unwrap(), "new");
        let left: Vec<_> = std::fs::read_dir(&apps)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(left, ["Needle.app"]);
        assert!(!image.with_extension("mounted").exists());
    }

    #[test]
    fn reads_releases_and_checksums() {
        let json: Value = serde_json::from_str(
            r#"{"tag_name":"v1.1.0","html_url":"https://github.com/x/y/releases/v1.1.0","draft":false,"prerelease":false,
            "assets":[{"name":"Needle-1.1.0-windows-x64.zip","browser_download_url":"https://d/zip"},
                      {"name":"Needle-Setup-1.1.0.exe","browser_download_url":"https://d/setup"},
                      {"name":"SHA256SUMS.txt","browser_download_url":"https://d/sums"}]}"#,
        )
        .unwrap();
        let windows = Some(Package::WindowsInstaller);
        let release = from_json("1.0.0", &json, windows, "x86_64").unwrap();
        assert_eq!(release.version, "1.1.0");
        assert_eq!(release.installer_url, "https://d/setup");
        assert_eq!(release.checksums_url.as_deref(), Some("https://d/sums"));
        assert!(from_json("1.1.0", &json, windows, "x86_64").is_none());
        let list = "ABC123  Needle-Setup-1.1.0.exe\ndef  other.zip\n";
        assert_eq!(
            expected_hash(list, "Needle-Setup-1.1.0.exe").as_deref(),
            Some("abc123")
        );
        assert_eq!(expected_hash(list, "missing.exe"), None);
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("f");
        std::fs::write(&file, b"abc").unwrap();
        assert_eq!(
            sha256_file(&file).unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
