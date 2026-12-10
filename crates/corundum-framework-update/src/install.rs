//! Replacing the running executable with a newer release.

#[cfg(all(feature = "cli", feature = "self-update"))]
use std::io::BufRead;
#[cfg(feature = "self-update")]
use std::io::Write as _;
use std::path::{Path, PathBuf};
#[cfg(feature = "self-update")]
use std::time::Duration;

use serde::Deserialize;

#[cfg(feature = "self-update")]
use crate::Error;
#[cfg(feature = "self-update")]
use crate::Result;
#[cfg(all(feature = "cli", feature = "self-update"))]
use crate::release::latest_release;
use crate::release::{Release, ReleaseSource};

/// The most a download may weigh. A release binary is tens of megabytes; this only stops a
/// runaway response from filling memory.
#[cfg(feature = "self-update")]
const MAX_DOWNLOAD: u64 = 512 * 1024 * 1024;

/// How long one download may take.
#[cfg(feature = "self-update")]
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(15 * 60);

/// The `update` subcommand's arguments: replace this executable with its newest release.
#[cfg(feature = "cli")]
#[derive(Clone, Debug, Default, clap::Args)]
pub struct UpdateArgs {
    /// Only say whether a newer release exists; download nothing.
    #[arg(long)]
    pub check: bool,
    /// Install without asking first.
    #[arg(long, short = 'y')]
    pub yes: bool,
}

/// How the running executable came to be where it is, which decides whether `update` may
/// replace it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InstallMethod {
    /// Downloaded from a release and placed by hand: `update` replaces it.
    Release,
    /// `cargo install`, under `$CARGO_HOME/bin`: cargo's records would no longer match a
    /// replaced file, so `update` says to run `cargo install` instead.
    Cargo,
    /// `cargo binstall`, under `$CARGO_HOME/bin` and recorded in
    /// `$CARGO_HOME/binstall/crates-v1.json`: `update` says to run `cargo binstall` again.
    Binstall {
        /// The crate it was installed from.
        crate_name: String,
        /// Where that crate came from.
        source: BinstallSource,
    },
    /// A system or package-manager location (`/usr/bin`, the Nix store, Homebrew): the
    /// package manager updates it.
    PackageManager,
    /// A store's own package (Flatpak, Snap, MSIX, Mac App Store): the store updates it, and
    /// replacing a file inside it would fail or be undone.
    Store(StoreKind),
    /// A package (corundum-framework-package's: an installed Windows app, a macOS bundle, an
    /// AppImage): the app updates itself from its own settings, not by replacing the file.
    Package,
}

/// The store an app was installed from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StoreKind {
    /// Flathub, or another Flatpak remote.
    Flatpak,
    /// The Snap Store.
    Snap,
    /// The Microsoft Store (an MSIX package).
    Msix,
    /// The Mac App Store.
    MacAppStore,
}

/// What the running process says about the package it runs in: the facts that are not in the
/// executable's path.
#[derive(Clone, Debug)]
pub(crate) struct Probe {
    /// The file system root, where Flatpak puts `.flatpak-info`.
    pub root: PathBuf,
    /// Running as a snap (`$SNAP` is set).
    pub snap: bool,
    /// Running with MSIX package identity.
    pub msix: bool,
    /// `$APPIMAGE`, the AppImage file the process runs from.
    pub appimage: Option<PathBuf>,
}

impl Probe {
    /// Ask this process.
    pub(crate) fn detect() -> Self {
        Self {
            root: PathBuf::from("/"),
            snap: std::env::var_os("SNAP").is_some_and(|v| !v.is_empty()),
            msix: has_package_identity(),
            appimage: std::env::var_os("APPIMAGE")
                .filter(|v| !v.is_empty())
                .map(PathBuf::from),
        }
    }
}

/// Whether the process has MSIX package identity.
#[cfg(windows)]
fn has_package_identity() -> bool {
    use windows::Win32::Foundation::ERROR_INSUFFICIENT_BUFFER;
    use windows::Win32::Storage::Packaging::Appx::GetCurrentPackageFullName;
    let mut len = 0u32;
    // SAFETY: a null buffer with a zero length only asks for the length.
    let status = unsafe { GetCurrentPackageFullName(&mut len, None) };
    // With a package the zero length is too small; without one the error is NO_PACKAGE.
    status == ERROR_INSUFFICIENT_BUFFER
}

#[cfg(not(windows))]
fn has_package_identity() -> bool {
    false
}

/// Where `cargo binstall` took a crate from, which decides how to run it again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BinstallSource {
    /// crates.io: `cargo binstall <crate>`.
    Registry,
    /// A git repository, by its URL without the commit: `cargo binstall --git <url> <crate>`.
    /// The crates that are only released on GitHub, such as the desktop apps.
    Git(String),
    /// A local manifest, or a source this does not know.
    Other,
}

/// How the executable at `exe` was installed, judged by where it is and, under
/// `$CARGO_HOME/bin`, by `cargo binstall`'s records. `cargo_home` is `$CARGO_HOME`, or
/// `~/.cargo` when unset.
pub fn install_method(exe: &Path, cargo_home: Option<&Path>) -> InstallMethod {
    install_method_with(exe, cargo_home, &Probe::detect())
}

/// [`install_method`] with what the process says about its package given as `probe`.
pub(crate) fn install_method_with(
    exe: &Path,
    cargo_home: Option<&Path>,
    probe: &Probe,
) -> InstallMethod {
    if probe.root.join(".flatpak-info").exists() {
        return InstallMethod::Store(StoreKind::Flatpak);
    }
    if probe.snap {
        return InstallMethod::Store(StoreKind::Snap);
    }
    if probe.msix {
        return InstallMethod::Store(StoreKind::Msix);
    }
    // `App.app/Contents/MacOS/<exe>`, with the App Store's receipt beside `MacOS`.
    if let Some(macos) = exe.parent()
        && let Some(contents) = macos.parent()
        && macos.file_name().is_some_and(|d| d == "MacOS")
        && contents.file_name().is_some_and(|d| d == "Contents")
        && contents.join("_MASReceipt").join("receipt").exists()
    {
        return InstallMethod::Store(StoreKind::MacAppStore);
    }
    if corundum_framework_platform::package::current_with(exe, probe.appimage.as_deref()).is_some()
    {
        return InstallMethod::Package;
    }
    if let Some(home) = cargo_home
        && exe.starts_with(home.join("bin"))
    {
        let records = std::fs::read_to_string(home.join("binstall").join("crates-v1.json"));
        let bin = exe.file_name().and_then(|name| name.to_str()).map(|name| {
            name.strip_suffix(std::env::consts::EXE_SUFFIX)
                .unwrap_or(name)
        });
        return match (records, bin) {
            (Ok(records), Some(bin)) => binstalled(&records, bin),
            _ => None,
        }
        .unwrap_or(InstallMethod::Cargo);
    }
    // `/usr/local` is where binaries placed by hand go; the rest of `/usr` is the
    // distribution's.
    if exe.starts_with("/usr/local") {
        return InstallMethod::Release;
    }
    const MANAGED: [&str; 7] = [
        "/usr",
        "/bin",
        "/sbin",
        "/nix",
        "/opt/homebrew",
        "/home/linuxbrew",
        "/snap",
    ];
    if MANAGED.iter().any(|dir| exe.starts_with(dir)) {
        return InstallMethod::PackageManager;
    }
    InstallMethod::Release
}

/// One crate in `$CARGO_HOME/binstall/crates-v1.json`, as far as this reads it.
#[derive(Deserialize)]
struct BinstallRecord {
    name: String,
    #[serde(default)]
    source: Option<BinstallRecordSource>,
    #[serde(default)]
    bins: Vec<String>,
}

#[derive(Deserialize)]
struct BinstallRecordSource {
    source_type: String,
    url: String,
}

/// How `cargo binstall` installed the binary `bin`, from `records`, the contents of
/// `$CARGO_HOME/binstall/crates-v1.json`: one JSON object per crate, one after another. `None`
/// when binstall did not install it, which leaves `cargo install`.
///
/// A binary binstall installed and `cargo install` replaced afterwards still reads as
/// binstall's; running binstall again puts the release back, which is what `update` is for.
fn binstalled(records: &str, bin: &str) -> Option<InstallMethod> {
    serde_json::Deserializer::from_str(records)
        .into_iter::<BinstallRecord>()
        .map_while(std::result::Result::ok)
        .filter(|record| record.bins.iter().any(|b| b == bin))
        .last()
        .map(|record| InstallMethod::Binstall {
            source: match record.source {
                Some(source) if source.source_type == "Registry" => BinstallSource::Registry,
                Some(source) if source.source_type == "Git" => {
                    let url = source
                        .url
                        .split_once('#')
                        .map_or(source.url.as_str(), |(u, _)| u);
                    BinstallSource::Git(url.to_owned())
                }
                _ => BinstallSource::Other,
            },
            crate_name: record.name,
        })
}

/// This machine as release files name it: `linux-x86_64`, `macos-aarch64`,
/// `windows-x86_64`.
pub fn platform() -> String {
    format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH)
}

/// The file a release publishes `base` under for this machine:
/// `<base>-<os>-<arch>`, with `.exe` on Windows.
pub fn asset_name(base: &str) -> String {
    format!("{base}-{}{}", platform(), std::env::consts::EXE_SUFFIX)
}

/// Write `bytes` to a new executable file `.update-*` in `dir`, flushed to disk. It is removed
/// when the returned file is dropped.
#[cfg(feature = "self-update")]
pub(crate) fn stage(dir: &Path, bytes: &[u8]) -> Result<tempfile::NamedTempFile> {
    let mut staged = tempfile::Builder::new()
        .prefix(".update-")
        .tempfile_in(dir)?;
    staged.write_all(bytes)?;
    staged.as_file().sync_all()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(staged.path(), std::fs::Permissions::from_mode(0o755))?;
    }
    Ok(staged)
}

/// Write `bytes` beside `exe` and hand the new file to `replace`, which puts it in `exe`'s
/// place. The staging file is removed afterwards, whatever `replace` did.
///
/// The staging file is in `exe`'s directory so the replacement is a rename on one file
/// system, never a half-written executable.
#[cfg(feature = "self-update")]
pub fn install(
    bytes: &[u8],
    exe: &Path,
    replace: impl FnOnce(&Path) -> std::io::Result<()>,
) -> Result<()> {
    let dir = exe.parent().ok_or_else(|| {
        Error::Io(std::io::Error::other(format!(
            "{} has no directory",
            exe.display()
        )))
    })?;
    let staged = stage(dir, bytes)?;
    replace(staged.path())?;
    Ok(())
}

/// How many attempts in a row may end without the download getting further before it is
/// given up.
#[cfg(feature = "self-update")]
const DOWNLOAD_ATTEMPTS: u32 = 5;

/// The wait before the first retry; it doubles with each failed attempt in a row.
#[cfg(feature = "self-update")]
const RETRY_DELAY: Duration = if cfg!(test) {
    Duration::from_millis(10)
} else {
    Duration::from_secs(1)
};

/// Why one attempt at a download ended early.
#[cfg(feature = "self-update")]
enum Attempt {
    /// It may work when tried again: the connection broke, timed out or the server failed.
    Retry(Error),
    /// Trying again will not help.
    Fatal(Error),
}

/// Download `url`, refusing anything larger than [`MAX_DOWNLOAD`].
///
/// A download cut off on the way is tried again, asking only for the part still missing
/// (an HTTP range) so a slow connection gets further each time; a server that does not
/// honour the range sends the whole file again. It is given up after [`DOWNLOAD_ATTEMPTS`]
/// attempts in a row that bring nothing new.
#[cfg(feature = "self-update")]
async fn download(client: &reqwest::Client, url: &str) -> Result<Vec<u8>> {
    let mut body = Vec::new();
    let mut furthest = 0;
    let mut failures = 0;
    loop {
        let error = match fetch(client, url, &mut body).await {
            Ok(()) => return Ok(body),
            Err(Attempt::Fatal(e)) => return Err(e),
            Err(Attempt::Retry(e)) => e,
        };
        if body.len() > furthest {
            furthest = body.len();
            failures = 0;
        }
        failures += 1;
        if failures >= DOWNLOAD_ATTEMPTS {
            return Err(Error::Http(format!(
                "{error} (gave up after {failures} attempts without progress)"
            )));
        }
        let delay = RETRY_DELAY * 2u32.pow(failures - 1);
        tracing::warn!(
            "{error}; retrying in {delay:?} from byte {} ({failures}/{DOWNLOAD_ATTEMPTS})",
            body.len()
        );
        tokio::time::sleep(delay).await;
    }
}

/// One attempt at downloading `url`, appending to `body` what an earlier attempt left off
/// at. `body` is emptied when the server sends the file from its start.
#[cfg(feature = "self-update")]
async fn fetch(
    client: &reqwest::Client,
    url: &str,
    body: &mut Vec<u8>,
) -> std::result::Result<(), Attempt> {
    use reqwest::StatusCode;
    let failed = |e: &dyn std::fmt::Display| Error::Http(format!("downloading {url}: {e}"));
    let mut request = client.get(url).timeout(DOWNLOAD_TIMEOUT);
    if !body.is_empty() {
        request = request.header(reqwest::header::RANGE, format!("bytes={}-", body.len()));
    }
    let mut response = request
        .send()
        .await
        .map_err(|e| Attempt::Retry(failed(&e)))?;
    let status = response.status();
    if status == StatusCode::RANGE_NOT_SATISFIABLE {
        body.clear();
        return Err(Attempt::Retry(failed(&"the server refused to resume")));
    }
    if let Err(e) = response.error_for_status_ref() {
        let transient = status.is_server_error()
            || status == StatusCode::REQUEST_TIMEOUT
            || status == StatusCode::TOO_MANY_REQUESTS;
        let e = failed(&e);
        return Err(if transient {
            Attempt::Retry(e)
        } else {
            Attempt::Fatal(e)
        });
    }
    let total = if status == StatusCode::PARTIAL_CONTENT {
        match content_range(&response) {
            Some((start, total)) if start == body.len() as u64 => total,
            _ => {
                body.clear();
                return Err(Attempt::Retry(failed(
                    &"the server resumed at another byte",
                )));
            }
        }
    } else {
        body.clear();
        response.content_length()
    };
    let too_large = || {
        Attempt::Fatal(Error::Http(format!(
            "{url} is larger than {MAX_DOWNLOAD} bytes"
        )))
    };
    if total.is_some_and(|n| n > MAX_DOWNLOAD) {
        return Err(too_large());
    }
    loop {
        match response.chunk().await {
            Ok(Some(chunk)) => {
                body.extend_from_slice(&chunk);
                if body.len() as u64 > MAX_DOWNLOAD {
                    return Err(too_large());
                }
            }
            Ok(None) => break,
            Err(e) => return Err(Attempt::Retry(failed(&e))),
        }
    }
    match total {
        Some(total) if (body.len() as u64) < total => Err(Attempt::Retry(failed(&format!(
            "the connection ended after {} of {total} bytes",
            body.len()
        )))),
        Some(total) if body.len() as u64 > total => {
            body.clear();
            Err(Attempt::Retry(failed(&format!(
                "more than the {total} bytes announced"
            ))))
        }
        _ => Ok(()),
    }
}

/// The first byte and the whole length a `206 Partial Content` response's `Content-Range`
/// names: `bytes <first>-<last>/<length or *>`.
#[cfg(feature = "self-update")]
fn content_range(response: &reqwest::Response) -> Option<(u64, Option<u64>)> {
    let value = response
        .headers()
        .get(reqwest::header::CONTENT_RANGE)?
        .to_str()
        .ok()?;
    let (range, total) = value.strip_prefix("bytes ")?.split_once('/')?;
    let start = range.split_once('-')?.0.trim().parse().ok()?;
    let total = match total.trim() {
        "*" => None,
        n => Some(n.parse().ok()?),
    };
    Some((start, total))
}

/// Download `release`'s file for this machine, the one `source` names with
/// [`ReleaseSource::asset`].
///
/// With a key ([`ReleaseSource::pubkey`]) the file's signature, `<file>.sig` in the same
/// release, is downloaded too, and the file is returned only when it is that key's signature
/// of this file ([`verify_signature`](crate::verify_signature)).
///
/// [`Error::NotConfigured`] when `source` names none, [`Error::NoAsset`] when the release has
/// no file for this platform, [`Error::Signature`] when the file is not signed or the signature
/// does not match, and [`Error::Http`] when the download fails, is empty or is larger than
/// [`MAX_DOWNLOAD`].
#[cfg(feature = "self-update")]
pub async fn download_asset(
    client: &reqwest::Client,
    source: &ReleaseSource,
    release: &Release,
) -> Result<Vec<u8>> {
    let base = source.asset_base().ok_or_else(|| {
        Error::NotConfigured(format!(
            "{} does not name a release file to download",
            source.repository()
        ))
    })?;
    let name = asset_name(base);
    let binary = release
        .assets
        .iter()
        .find(|a| a.name == name)
        .ok_or_else(|| {
            Error::NoAsset(format!(
                "{} {} has no {name}",
                source.repository(),
                release.version
            ))
        })?;
    let bytes = download(client, &binary.download_url).await?;
    if bytes.is_empty() {
        return Err(Error::Http(format!("{name} downloaded empty")));
    }
    if let Some(digest) = &binary.digest {
        check_digest(&bytes, digest, &name)?;
    }
    if let Some(pubkey) = source.update_pubkey() {
        let sig_name = format!("{name}.sig");
        let sig = release
            .assets
            .iter()
            .find(|a| a.name == sig_name)
            .ok_or_else(|| {
                Error::Signature(format!(
                    "{} {} has {name} but no signature {sig_name}",
                    source.repository(),
                    release.version
                ))
            })?;
        let signature = download(client, &sig.download_url).await?;
        let signature = String::from_utf8(signature)
            .map_err(|_| Error::Signature(format!("{sig_name} is not text")))?;
        crate::verify_signature(&bytes, &signature, pubkey, &name)?;
    }
    Ok(bytes)
}

/// Check `bytes` against GitHub's `digest` of the file `name`, `sha256:<hex>`. A digest of
/// another algorithm is not checked. This only catches a download broken on the way: whoever
/// can replace the file can replace the digest too, which the signature is for.
#[cfg(feature = "self-update")]
fn check_digest(bytes: &[u8], digest: &str, name: &str) -> Result<()> {
    use sha2::{Digest as _, Sha256};
    let Some(expected) = digest.strip_prefix("sha256:") else {
        return Ok(());
    };
    let actual: String = Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    if !actual.eq_ignore_ascii_case(expected) {
        return Err(Error::Http(format!(
            "{name} downloaded with SHA-256 {actual}, not {expected}"
        )));
    }
    Ok(())
}

/// The command that updates a binary installed as `method`, when there is one to run:
/// `cargo install` or `cargo binstall` with what it was installed from.
pub fn advice_command(source: &ReleaseSource, method: &InstallMethod) -> Option<String> {
    match (method, source.crate_name()) {
        (InstallMethod::Cargo, Some(name)) => Some(format!("cargo install {name} --locked")),
        (InstallMethod::Binstall { crate_name, source }, _) => match source {
            BinstallSource::Registry => Some(format!("cargo binstall {crate_name}")),
            BinstallSource::Git(url) => Some(format!("cargo binstall --git {url} {crate_name}")),
            BinstallSource::Other => None,
        },
        _ => None,
    }
}

/// What to tell the user to do about `release` when the binary installed as `method` is not
/// replaced in place: where to download it, or which package manager to ask.
pub fn advice(source: &ReleaseSource, release: &Release, method: &InstallMethod) -> String {
    if let Some(command) = advice_command(source, method) {
        let tool = match method {
            InstallMethod::Cargo => "cargo",
            _ => "cargo binstall",
        };
        return format!("installed with {tool}; run: {command}");
    }
    match method {
        InstallMethod::Cargo => "installed with cargo; update it with cargo install".to_owned(),
        InstallMethod::Binstall { .. } => {
            "installed with cargo binstall; update it with cargo binstall".to_owned()
        }
        InstallMethod::PackageManager => {
            "installed by a package manager; update it with that".to_owned()
        }
        InstallMethod::Store(store) => format!(
            "installed from {}; it updates there",
            match store {
                StoreKind::Flatpak => "Flathub",
                StoreKind::Snap => "the Snap Store",
                StoreKind::Msix => "the Microsoft Store",
                StoreKind::MacAppStore => "the Mac App Store",
            }
        ),
        InstallMethod::Package => "Updated by the app itself.".to_owned(),
        InstallMethod::Release => format!("download it from {}", release.url),
    }
}

/// `$CARGO_HOME`, or `~/.cargo`.
pub fn cargo_home() -> Option<PathBuf> {
    std::env::var_os("CARGO_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::home_dir().map(|home| home.join(".cargo")))
}

#[cfg(all(feature = "cli", feature = "self-update"))]
/// Carry out `update` for the binary `name` at `current`, whose releases `source` names;
/// returns the exit code.
///
/// Prints what it finds and does. Exit 0 is up to date, installed, or (with `--check`) a
/// newer release found; 1 is a newer release this binary does not install itself.
pub async fn run(
    args: &UpdateArgs,
    source: &ReleaseSource,
    name: &str,
    current: &str,
) -> Result<i32> {
    let current_v = semver::Version::parse(current).map_err(|e| {
        Error::NotConfigured(format!(
            "this binary's version {current:?} is not semver: {e}"
        ))
    })?;
    let client = crate::client(&format!("{name}/{current}"))?;
    let release = latest_release(&client, source).await?;
    if release.version <= current_v {
        println!(
            "{name} {current} is up to date (latest release {})",
            release.version
        );
        return Ok(0);
    }
    println!(
        "{name} {} is available (installed: {current}): {}",
        release.version, release.url
    );
    if args.check {
        return Ok(0);
    }

    if source.asset_base().is_none() {
        println!(
            "{name} does not update itself; {}",
            advice(source, &release, &InstallMethod::Release)
        );
        return Ok(1);
    }
    let exe = std::env::current_exe()?;
    let exe = exe.canonicalize().unwrap_or(exe);
    let method = install_method(&exe, cargo_home().as_deref());
    if method != InstallMethod::Release {
        println!("{} is {}", exe.display(), advice(source, &release, &method));
        return Ok(1);
    }

    if !args.yes
        && !confirm(&format!(
            "replace {} with {}?",
            exe.display(),
            release.version
        ))?
    {
        println!("not updated");
        return Ok(1);
    }
    let bytes = download_asset(&client, source, &release).await?;
    install(&bytes, &exe, |staged| self_replace::self_replace(staged))?;
    println!(
        "installed {name} {}; restart the {name} service to run it",
        release.version
    );
    Ok(0)
}

#[cfg(all(feature = "cli", feature = "self-update"))]
/// Ask `question` on the terminal; only `y` or `yes` is a yes.
fn confirm(question: &str) -> Result<bool> {
    print!("{question} [y/N] ");
    std::io::stdout().flush()?;
    let mut answer = String::new();
    std::io::stdin().lock().read_line(&mut answer)?;
    Ok(matches!(
        answer.trim().to_ascii_lowercase().as_str(),
        "y" | "yes"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn probe(root: &Path) -> Probe {
        Probe {
            root: root.to_owned(),
            snap: false,
            msix: false,
            appimage: None,
        }
    }

    #[test]
    fn a_package_is_the_package_s_to_update() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join("uninstall.exe"), "").unwrap();
        let exe = tmp.path().join("app.exe");
        let empty = tempfile::tempdir().unwrap();
        let method = install_method_with(&exe, None, &probe(empty.path()));
        assert_eq!(method, InstallMethod::Package);
        let source = ReleaseSource::github("o", "r");
        assert_eq!(advice_command(&source, &method), None);
    }

    #[test]
    fn advice_carries_the_command_to_run() {
        let source = ReleaseSource::github("o", "r").cargo_crate("app-crate");
        let release = Release {
            version: "1.0.0".parse().unwrap(),
            url: "https://example.test/r".to_owned(),
            assets: vec![],
        };
        let binstall = |source| InstallMethod::Binstall {
            crate_name: "app-crate".to_owned(),
            source,
        };
        let git = binstall(BinstallSource::Git("https://github.com/o/r".to_owned()));
        let cases = [
            (
                InstallMethod::Cargo,
                Some("cargo install app-crate --locked"),
                "installed with cargo; run: cargo install app-crate --locked",
            ),
            (
                binstall(BinstallSource::Registry),
                Some("cargo binstall app-crate"),
                "installed with cargo binstall; run: cargo binstall app-crate",
            ),
            (
                git,
                Some("cargo binstall --git https://github.com/o/r app-crate"),
                "installed with cargo binstall; run: cargo binstall --git https://github.com/o/r app-crate",
            ),
            (
                binstall(BinstallSource::Other),
                None,
                "installed with cargo binstall; update it with cargo binstall",
            ),
            (
                InstallMethod::PackageManager,
                None,
                "installed by a package manager; update it with that",
            ),
            (
                InstallMethod::Release,
                None,
                "download it from https://example.test/r",
            ),
        ];
        for (method, command, words) in cases {
            assert_eq!(advice_command(&source, &method).as_deref(), command);
            assert_eq!(advice(&source, &release, &method), words);
        }
        let bare = ReleaseSource::github("o", "r");
        assert_eq!(advice_command(&bare, &InstallMethod::Cargo), None);
        assert_eq!(
            advice(&bare, &release, &InstallMethod::Cargo),
            "installed with cargo; update it with cargo install"
        );
    }

    #[test]
    fn a_binary_is_replaced_only_where_it_was_placed_by_hand() {
        let home = Path::new("/home/u/.cargo");
        let root = tempfile::tempdir().unwrap();
        let method = |p: &str| install_method_with(Path::new(p), Some(home), &probe(root.path()));
        assert_eq!(method("/home/u/.cargo/bin/app"), InstallMethod::Cargo);
        assert_eq!(method("/usr/bin/app"), InstallMethod::PackageManager);
        assert_eq!(
            method("/nix/store/abc-app/bin/app"),
            InstallMethod::PackageManager
        );
        assert_eq!(
            method("/opt/homebrew/bin/app"),
            InstallMethod::PackageManager
        );
        assert_eq!(method("/usr/local/bin/app"), InstallMethod::Release);
        assert_eq!(method("/home/u/.local/bin/app"), InstallMethod::Release);
    }

    #[test]
    fn an_app_in_a_store_package_is_the_store_s_to_update() {
        let tmp = tempfile::tempdir().unwrap();
        let exe = Path::new("/home/u/.local/bin/app");
        let method = |p: &Probe| install_method_with(exe, None, p);
        assert_eq!(method(&probe(tmp.path())), InstallMethod::Release);

        std::fs::write(tmp.path().join(".flatpak-info"), "").unwrap();
        assert_eq!(
            method(&probe(tmp.path())),
            InstallMethod::Store(StoreKind::Flatpak)
        );

        let empty = tempfile::tempdir().unwrap();
        let snap = Probe {
            snap: true,
            ..probe(empty.path())
        };
        assert_eq!(method(&snap), InstallMethod::Store(StoreKind::Snap));
        let msix = Probe {
            msix: true,
            ..probe(empty.path())
        };
        assert_eq!(method(&msix), InstallMethod::Store(StoreKind::Msix));
    }

    #[test]
    fn a_mac_app_store_bundle_is_recognised_by_its_receipt() {
        let tmp = tempfile::tempdir().unwrap();
        let contents = tmp.path().join("App.app").join("Contents");
        std::fs::create_dir_all(contents.join("MacOS")).unwrap();
        let exe = contents.join("MacOS").join("app");
        let p = probe(tmp.path());
        assert_eq!(install_method_with(&exe, None, &p), InstallMethod::Release);
        std::fs::create_dir(contents.join("_MASReceipt")).unwrap();
        std::fs::write(contents.join("_MASReceipt").join("receipt"), "").unwrap();
        assert_eq!(
            install_method_with(&exe, None, &p),
            InstallMethod::Store(StoreKind::MacAppStore)
        );
    }

    #[test]
    fn binstall_s_records_name_the_crate_and_where_it_came_from() {
        let records = concat!(
            r#"{"name":"dioxus-cli","version_req":"*","current_version":"0.7.3","#,
            r#""source":{"source_type":"Registry","url":"https://github.com/rust-lang/crates.io-index"},"#,
            r#""target":"x86_64-unknown-linux-gnu","bins":["dx"]}"#,
            r#"{"name":"sapphire-journal-desktop","version_req":"*","current_version":"0.3.0","#,
            r#""source":{"source_type":"Git","url":"https://github.com/sapphire-turtle/sapphire-journal#b05d5c2"},"#,
            r#""target":"x86_64-unknown-linux-gnu","bins":["sapphire-journal-desktop"]}"#,
        );
        assert_eq!(
            binstalled(records, "dx"),
            Some(InstallMethod::Binstall {
                crate_name: "dioxus-cli".to_owned(),
                source: BinstallSource::Registry,
            })
        );
        assert_eq!(
            binstalled(records, "sapphire-journal-desktop"),
            Some(InstallMethod::Binstall {
                crate_name: "sapphire-journal-desktop".to_owned(),
                source: BinstallSource::Git(
                    "https://github.com/sapphire-turtle/sapphire-journal".to_owned()
                ),
            })
        );
        assert_eq!(binstalled(records, "sapphire-journal"), None);
        assert_eq!(binstalled("", "dx"), None);
    }

    #[test]
    fn a_binary_under_cargo_s_bin_is_binstall_s_only_when_it_says_so() {
        let tmp = tempfile::tempdir().unwrap();
        let exe = tmp
            .path()
            .join("bin")
            .join(format!("dx{}", std::env::consts::EXE_SUFFIX));
        assert_eq!(
            install_method_with(&exe, Some(tmp.path()), &probe(tmp.path())),
            InstallMethod::Cargo
        );
        std::fs::create_dir(tmp.path().join("binstall")).unwrap();
        std::fs::write(
            tmp.path().join("binstall").join("crates-v1.json"),
            r#"{"name":"dioxus-cli","source":{"source_type":"Registry","url":""},"bins":["dx"]}"#,
        )
        .unwrap();
        assert_eq!(
            install_method_with(&exe, Some(tmp.path()), &probe(tmp.path())),
            InstallMethod::Binstall {
                crate_name: "dioxus-cli".to_owned(),
                source: BinstallSource::Registry,
            }
        );
    }

    #[test]
    fn the_asset_names_this_machine() {
        let name = asset_name("sapphire-bridge");
        assert!(name.starts_with("sapphire-bridge-"));
        assert!(name.contains(std::env::consts::OS));
        assert!(name.contains(std::env::consts::ARCH));
    }

    #[test]
    #[cfg(feature = "self-update")]
    fn install_puts_the_bytes_in_place_and_leaves_no_staging_file() {
        let tmp = tempfile::tempdir().unwrap();
        let exe = tmp.path().join("app");
        std::fs::write(&exe, b"old").unwrap();
        install(b"new", &exe, |staged| {
            std::fs::copy(staged, &exe).map(|_| ())
        })
        .unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"new");
        let left: Vec<_> = std::fs::read_dir(tmp.path()).unwrap().collect();
        assert_eq!(left.len(), 1, "the staging file is gone");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let staged_mode = std::fs::metadata(&exe).unwrap().permissions().mode();
            assert_eq!(
                staged_mode & 0o111,
                0o111,
                "the copy keeps the executable bit"
            );
        }
    }

    #[cfg(feature = "self-update")]
    mod download {
        use super::*;
        use crate::latest_release;

        fn v(s: &str) -> semver::Version {
            semver::Version::parse(s).unwrap()
        }

        /// Serve the routes `routes` builds from the server's own root (path → body) on a
        /// loopback port until the test ends; returns the root.
        async fn serve(routes: impl FnOnce(&str) -> Vec<(String, Vec<u8>)>) -> String {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let root = format!("http://{}", listener.local_addr().unwrap());
            let routes = routes(&root);
            tokio::spawn(async move {
                loop {
                    let (mut socket, _) = listener.accept().await.unwrap();
                    let mut buf = vec![0u8; 8192];
                    let n = socket.read(&mut buf).await.unwrap();
                    let request = String::from_utf8_lossy(&buf[..n]);
                    let path = request.split_whitespace().nth(1).unwrap_or("").to_owned();
                    let (status, body) = match routes.iter().find(|(p, _)| *p == path) {
                        Some((_, body)) => ("200 OK", body.clone()),
                        None => ("404 Not Found", Vec::new()),
                    };
                    let head = format!(
                        "HTTP/1.1 {status}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                        body.len()
                    );
                    socket.write_all(head.as_bytes()).await.unwrap();
                    socket.write_all(&body).await.unwrap();
                }
            });
            root
        }

        const RELEASES: &str = "/repos/o/r/releases?per_page=100";

        /// A repository with release 0.20.0 of `app`: its file for this machine.
        async fn repository(binary: &[u8]) -> String {
            let name = asset_name("app");
            let binary = binary.to_vec();
            serve(move |root| {
                let releases = format!(
                    r#"[{{"tag_name":"v0.20.0","html_url":"{root}/r/v0.20.0","assets":[
                        {{"name":"{name}","browser_download_url":"{root}/dl/{name}"}}]}}]"#
                );
                vec![
                    (RELEASES.to_owned(), releases.into_bytes()),
                    (format!("/dl/{name}"), binary),
                ]
            })
            .await
        }

        #[tokio::test]
        async fn a_release_is_fetched_end_to_end() {
            let root = repository(b"new binary").await;
            let source = ReleaseSource::github("o", "r").api_base(&root).asset("app");
            let client = crate::client("test/0.0.0").unwrap();
            let release = latest_release(&client, &source).await.unwrap();
            assert_eq!(release.version, v("0.20.0"));
            let bytes = download_asset(&client, &source, &release).await.unwrap();
            assert_eq!(bytes, b"new binary");
        }

        /// A repository with release 0.20.0 of `app`: its file for this machine, and that
        /// file's signature `sig` when there is one.
        async fn signed_repository(binary: &[u8], sig: Option<String>) -> String {
            let name = asset_name("app");
            let binary = binary.to_vec();
            serve(move |root| {
                let sig_asset = match sig {
                    Some(_) => format!(
                        r#",{{"name":"{name}.sig","browser_download_url":"{root}/dl/{name}.sig"}}"#
                    ),
                    None => String::new(),
                };
                let releases = format!(
                    r#"[{{"tag_name":"v0.20.0","html_url":"{root}/r/v0.20.0","assets":[
                        {{"name":"{name}","browser_download_url":"{root}/dl/{name}"}}{sig_asset}]}}]"#
                );
                let mut routes = vec![
                    (RELEASES.to_owned(), releases.into_bytes()),
                    (format!("/dl/{name}"), binary),
                ];
                if let Some(sig) = sig {
                    routes.push((format!("/dl/{name}.sig"), sig.into_bytes()));
                }
                routes
            })
            .await
        }

        async fn fetch_signed(root: &str, pubkey: &str) -> Result<Vec<u8>> {
            let source = ReleaseSource::github("o", "r")
                .api_base(root)
                .asset("app")
                .pubkey(pubkey);
            let client = crate::client("test/0.0.0").unwrap();
            let release = latest_release(&client, &source).await.unwrap();
            download_asset(&client, &source, &release).await
        }

        #[tokio::test]
        async fn a_signed_release_is_fetched_when_its_signature_matches() {
            let key = crate::verify::tests::Key::new();
            let sig = key.sign(b"new binary", &asset_name("app"));
            let root = signed_repository(b"new binary", Some(sig)).await;
            assert_eq!(
                fetch_signed(&root, &key.public).await.unwrap(),
                b"new binary"
            );
        }

        #[tokio::test]
        async fn a_release_whose_file_is_not_the_signed_one_is_refused() {
            let key = crate::verify::tests::Key::new();
            let sig = key.sign(b"new binary", &asset_name("app"));
            let root = signed_repository(b"swapped binary", Some(sig)).await;
            let err = fetch_signed(&root, &key.public).await.unwrap_err();
            assert!(matches!(err, Error::Signature(_)), "{err}");
        }

        #[tokio::test]
        async fn an_unsigned_release_is_refused_when_a_key_is_named() {
            let key = crate::verify::tests::Key::new();
            let root = signed_repository(b"new binary", None).await;
            let err = fetch_signed(&root, &key.public).await.unwrap_err();
            assert!(matches!(err, Error::Signature(_)), "{err}");
        }

        #[test]
        fn a_download_is_checked_against_github_s_sha256() {
            // SHA-256 of "abc".
            let abc = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
            check_digest(b"abc", &format!("sha256:{abc}"), "f").unwrap();
            check_digest(b"abc", &format!("sha256:{}", abc.to_uppercase()), "f").unwrap();
            let err = check_digest(b"abd", &format!("sha256:{abc}"), "f").unwrap_err();
            assert!(matches!(err, Error::Http(_)), "{err}");
            // Another algorithm is left to the signature.
            check_digest(b"abd", "sha512:00", "f").unwrap();
        }

        #[tokio::test]
        async fn an_empty_download_is_refused() {
            let root = repository(b"").await;
            let source = ReleaseSource::github("o", "r").api_base(&root).asset("app");
            let client = crate::client("test/0.0.0").unwrap();
            let release = latest_release(&client, &source).await.unwrap();
            let err = download_asset(&client, &source, &release)
                .await
                .unwrap_err();
            assert!(matches!(err, Error::Http(_)), "{err}");
        }

        #[tokio::test]
        async fn a_release_without_this_platforms_file_is_refused() {
            let root = serve(|_| {
                vec![(
                    RELEASES.to_owned(),
                    br#"[{"tag_name":"v0.20.0","html_url":"https://example.invalid","assets":[]}]"#
                        .to_vec(),
                )]
            })
            .await;
            let source = ReleaseSource::github("o", "r").api_base(&root).asset("app");
            let client = crate::client("test/0.0.0").unwrap();
            let release = latest_release(&client, &source).await.unwrap();
            let err = download_asset(&client, &source, &release)
                .await
                .unwrap_err();
            assert!(matches!(err, Error::NoAsset(_)), "{err}");
        }

        /// Serve `respond(request, n)` on a loopback port, the raw response to the `n`th
        /// request (from 0), and close the connection after it: a response that announces
        /// more bytes than it holds is one cut off on the way. Returns the URL and the count
        /// of requests served.
        async fn serve_raw(
            respond: impl Fn(&str, usize) -> Vec<u8> + Send + 'static,
        ) -> (String, std::sync::Arc<std::sync::atomic::AtomicUsize>) {
            use std::sync::atomic::Ordering;
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let url = format!("http://{}/file", listener.local_addr().unwrap());
            let count = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
            let served = count.clone();
            tokio::spawn(async move {
                loop {
                    let (mut socket, _) = listener.accept().await.unwrap();
                    let mut buf = vec![0u8; 8192];
                    let n = socket.read(&mut buf).await.unwrap();
                    let request = String::from_utf8_lossy(&buf[..n]).to_ascii_lowercase();
                    let response = respond(&request, served.fetch_add(1, Ordering::SeqCst));
                    socket.write_all(&response).await.unwrap();
                    socket.shutdown().await.ok();
                }
            });
            (url, count)
        }

        /// A response of `status` with `headers` announcing `length` bytes and holding `body`.
        fn raw(status: &str, headers: &str, length: usize, body: &[u8]) -> Vec<u8> {
            let mut out = format!(
                "HTTP/1.1 {status}\r\ncontent-length: {length}\r\nconnection: close\r\n{headers}\r\n"
            )
            .into_bytes();
            out.extend_from_slice(body);
            out
        }

        const FILE: &[u8] = b"0123456789abcdefghij";

        #[tokio::test]
        async fn a_cut_off_download_resumes_where_it_stopped() {
            let (url, count) = serve_raw(|request, n| {
                let len = FILE.len();
                match n {
                    0 => {
                        assert!(!request.contains("range:"), "{request}");
                        raw("200 OK", "", len, &FILE[..8])
                    }
                    1 => {
                        assert!(request.contains("range: bytes=8-"), "{request}");
                        let head = format!("content-range: bytes 8-{}/{len}\r\n", len - 1);
                        raw("206 Partial Content", &head, len - 8, &FILE[8..14])
                    }
                    _ => {
                        assert!(request.contains("range: bytes=14-"), "{request}");
                        let head = format!("content-range: bytes 14-{}/{len}\r\n", len - 1);
                        raw("206 Partial Content", &head, len - 14, &FILE[14..])
                    }
                }
            })
            .await;
            let client = crate::client("test/0.0.0").unwrap();
            assert_eq!(download(&client, &url).await.unwrap(), FILE);
            assert_eq!(count.load(std::sync::atomic::Ordering::SeqCst), 3);
        }

        #[tokio::test]
        async fn a_server_ignoring_the_range_sends_the_file_again() {
            let (url, _) = serve_raw(|_, n| match n {
                0 => raw("200 OK", "", FILE.len(), &FILE[..5]),
                _ => raw("200 OK", "", FILE.len(), FILE),
            })
            .await;
            let client = crate::client("test/0.0.0").unwrap();
            assert_eq!(download(&client, &url).await.unwrap(), FILE);
        }

        #[tokio::test]
        async fn a_server_error_is_retried() {
            let (url, _) = serve_raw(|_, n| match n {
                0 => raw("503 Service Unavailable", "", 0, b""),
                _ => raw("200 OK", "", FILE.len(), FILE),
            })
            .await;
            let client = crate::client("test/0.0.0").unwrap();
            assert_eq!(download(&client, &url).await.unwrap(), FILE);
        }

        #[tokio::test]
        async fn a_missing_file_is_not_retried() {
            let (url, count) = serve_raw(|_, _| raw("404 Not Found", "", 0, b"")).await;
            let client = crate::client("test/0.0.0").unwrap();
            let err = download(&client, &url).await.unwrap_err();
            assert!(matches!(err, Error::Http(_)), "{err}");
            assert_eq!(count.load(std::sync::atomic::Ordering::SeqCst), 1);
        }

        #[tokio::test]
        async fn a_download_that_gets_no_further_is_given_up() {
            let (url, count) = serve_raw(|_, _| raw("200 OK", "", FILE.len(), &FILE[..5])).await;
            let client = crate::client("test/0.0.0").unwrap();
            let err = download(&client, &url).await.unwrap_err();
            assert!(err.to_string().contains("gave up"), "{err}");
            assert_eq!(
                count.load(std::sync::atomic::Ordering::SeqCst),
                DOWNLOAD_ATTEMPTS as usize
            );
        }
    }
}
