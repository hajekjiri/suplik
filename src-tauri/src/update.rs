//! Updates from GitHub Releases: verify the signature, download, check the hash, swap the program and start it again.
//!
//! Every release carries `update.json` and its signature. Only the key holder can sign it, so not even someone who
//! took over GitHub or the network could slip in their own program. The signed file also holds the hash of every build.
use ed25519_dalek::{Signature, VerifyingKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

const RELEASES: &str = "https://github.com/hajekjiri/suplik/releases";
pub const PAGE: &str = "https://github.com/hajekjiri/suplik/releases/latest";
const KEY: &str = include_str!("../data/update-key.pub");
/// Argument telling the new version to wait until the old one has ended.
pub const WAIT: &str = "--after-update";
const MAX_SIZE: u64 = 300 << 20;

#[derive(Deserialize, Serialize, Clone, Debug)]
pub struct Target { pub name: String, pub size: u64, pub sha256: String }
#[derive(Deserialize, Serialize, Clone, Debug)]
pub struct Manifest { pub version: String, #[serde(default)] pub notes: Vec<String>, pub files: HashMap<String, Target> }

/// Bytes downloaded and total, for the progress bar.
pub static PROGRESS: Mutex<(u64, u64)> = Mutex::new((0, 0));

pub const fn os() -> &'static str {
    if cfg!(windows) { "windows" } else if cfg!(target_os = "macos") { "mac" } else { "linux" }
}
fn base() -> String {
    // Only development builds can load releases from elsewhere.
    #[cfg(debug_assertions)]
    if let Ok(u) = std::env::var("SUPLIK_RELEASES_URL") { return u }
    RELEASES.into()
}
/// Certificates are checked by the system, so company networks with their own authority work too.
pub fn tls() -> ureq::tls::TlsConfig { ureq::tls::TlsConfig::builder().provider(ureq::tls::TlsProvider::NativeTls).root_certs(ureq::tls::RootCerts::PlatformVerifier).build() }
fn get(url: &str) -> Result<ureq::Body, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .https_only(!cfg!(debug_assertions)).user_agent("Suplik")
        .tls_config(tls())
        .timeout_connect(Some(Duration::from_secs(15))).timeout_recv_response(Some(Duration::from_secs(20))).timeout_global(Some(Duration::from_secs(1800)))
        .build().into();
    Ok(agent.get(url).call().map_err(|e| format!("{url}: {e}"))?.into_body())
}
fn small(url: &str) -> Result<Vec<u8>, String> {
    let mut b = vec![];
    get(url)?.into_reader().take(256 << 10).read_to_end(&mut b).map_err(|e| e.to_string())?;
    Ok(b)
}
fn parts(v: &str) -> Option<[u32; 3]> {
    let p: Vec<u32> = v.split('.').map(|x| x.parse().ok()).collect::<Option<_>>()?;
    p.try_into().ok()
}
pub fn newer(a: &str, b: &str) -> bool { matches!((parts(a), parts(b)), (Some(a), Some(b)) if a > b) }

pub fn verify(key: &str, data: &[u8], signature: &str) -> Result<Manifest, String> {
    let key: [u8; 32] = unhex(key).ok_or("Malformed key.")?;
    let sig: [u8; 64] = unhex(signature).ok_or("Malformed signature.")?;
    VerifyingKey::from_bytes(&key).and_then(|k| k.verify_strict(data, &Signature::from_bytes(&sig))).map_err(|_| "The update signature does not match.")?;
    let m: Manifest = serde_json::from_slice(data).map_err(|e| e.to_string())?;
    if parts(&m.version).is_none() || m.files.values().any(|f| f.name.contains(['/', '\\', ':']) || f.name.contains("..") || f.size > MAX_SIZE) {
        return Err("Unexpected shape of the update manifest.".into());
    }
    Ok(m)
}
pub fn unhex<const N: usize>(s: &str) -> Option<[u8; N]> {
    let s = s.trim();
    if s.len() != N * 2 || !s.is_ascii() { return None }
    let v: Vec<u8> = (0..N).map(|i| u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).ok()).collect::<Option<_>>()?;
    v.try_into().ok()
}
pub fn hex(b: &[u8]) -> String { b.iter().map(|x| format!("{x:02x}")).collect() }

/// Manifest of the latest stable release, or of exactly the given version.
pub fn manifest(version: Option<&str>) -> Result<Manifest, String> {
    let folder = match version {
        None => format!("{}/latest/download", base()),
        Some(v) if parts(v).is_some() => format!("{}/download/v{v}", base()),
        Some(v) => return Err(format!("{v} is not a version number.")),
    };
    let url = format!("{folder}/update.json");
    let m = verify(KEY, &small(&url)?, &String::from_utf8_lossy(&small(&format!("{url}.sig"))?))?;
    if version.is_some_and(|v| v != m.version) { return Err("The release manifest is for a different version.".into()) }
    Ok(m)
}

/// What gets swapped: the program file, on macOS the whole .app folder.
#[derive(Debug, PartialEq)]
pub struct Place { pub current: PathBuf }
pub fn place() -> Result<Place, String> {
    let exe = if cfg!(target_os = "linux") { std::env::var_os("APPIMAGE").map(PathBuf::from).ok_or("Not running as an AppImage.")? } else { std::env::current_exe().map_err(|e| e.to_string())? };
    let current = if cfg!(target_os = "macos") { exe.ancestors().find(|p| p.extension().is_some_and(|e| e == "app")).ok_or("Not running as an app bundle.")?.to_path_buf() } else { exe };
    // macOS runs freshly downloaded apps from a read-only temporary folder until they are moved.
    let probe = beside(&current, "probe");
    // An app opened right from its disk image has to be moved first as well.
    let image = cfg!(target_os = "macos") && current.starts_with("/Volumes");
    File::create(&probe).map_err(|_| if image { "MOVE_APP" } else { "The program folder is not writable." })?;
    let _ = std::fs::remove_file(probe);
    Ok(Place { current })
}
/// A hidden file right next to the program, so on the same disk, which makes the swap a mere rename.
fn beside(current: &Path, what: &str) -> PathBuf {
    current.with_file_name(format!(".{}.{what}", current.file_name().unwrap_or_default().to_string_lossy()))
}
/// Swaps the program. If the second step fails, the original is put back.
pub fn swap(current: &Path, new: &Path) -> std::io::Result<()> {
    let old = beside(current, "old");
    remove(&old);
    std::fs::rename(current, &old)?; // a running program can be renamed even on Windows, but not overwritten
    std::fs::rename(new, current).inspect_err(|_| { let _ = std::fs::rename(&old, current); })
}
fn remove(p: &Path) { let _ = if p.is_dir() { std::fs::remove_dir_all(p) } else { std::fs::remove_file(p) }; }
/// After the new version has started fine, cleans up the previous one.
pub fn clean() {
    if let Ok(p) = place() { for what in ["old", "new", "download"] { remove(&beside(&p.current, what)) } }
}
/// Copies the data and hashes it on the way; a file that does not match is deleted.
pub fn save(from: &mut dyn Read, to: &Path, t: &Target, mut progress: impl FnMut(u64)) -> Result<(), String> {
    let result = (|| {
        let (mut out, mut hash, mut done, mut buf) = (File::create(to).map_err(|e| e.to_string())?, Sha256::new(), 0u64, vec![0; 64 << 10]);
        loop {
            let n = from.read(&mut buf).map_err(|e| e.to_string())?;
            if n == 0 { break }
            done += n as u64;
            if done > t.size { return Err("The downloaded file is larger than expected.".to_string()) }
            hash.update(&buf[..n]);
            out.write_all(&buf[..n]).map_err(|e| e.to_string())?;
            progress(done);
        }
        out.sync_all().map_err(|e| e.to_string())?;
        if done != t.size || hex(&hash.finalize()) != t.sha256.to_lowercase() { return Err("The downloaded file does not match its hash.".into()) }
        Ok(())
    })();
    if result.is_err() { remove(to) }
    result
}
/// Downloads, verifies and swaps. Returns the path of the new program.
pub fn install(version: Option<&str>) -> Result<PathBuf, String> {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.try_lock().map_err(|_| "An update is already running.")?;
    let m = manifest(version)?; // again and with the signature, not what the window holds
    if !newer(&m.version, env!("CARGO_PKG_VERSION")) { return Err("Nothing to update.".into()) }
    let t = m.files.get(os()).ok_or("This release has no build for this system.")?;
    let current = place()?.current;
    let (down, new) = (beside(&current, "download"), beside(&current, "new"));
    remove(&new);
    *PROGRESS.lock().unwrap() = (0, t.size);
    let mut body = get(&format!("{}/download/v{}/{}", base(), m.version, t.name))?;
    save(&mut body.as_reader(), &down, t, |n| PROGRESS.lock().unwrap().0 = n)?;
    prepare(&down, &new)?;
    swap(&current, &new).map_err(|e| format!("Could not swap the program: {e}"))?;
    remove(&down);
    Ok(current)
}
#[cfg(target_os = "macos")]
fn prepare(down: &Path, new: &Path) -> Result<(), String> {
    let run = |c: &str, a: &[&std::ffi::OsStr]| std::process::Command::new(c).args(a).stdout(std::process::Stdio::null()).status().is_ok_and(|s| s.success());
    let volume = new.with_extension("volume");
    std::fs::create_dir_all(&volume).map_err(|e| e.to_string())?;
    if !run("/usr/bin/hdiutil", &["attach".as_ref(), "-nobrowse".as_ref(), "-readonly".as_ref(), "-noautoopen".as_ref(), "-mountpoint".as_ref(), volume.as_ref(), down.as_ref()]) {
        remove(&volume);
        return Err("The downloaded disk image cannot be opened.".into());
    }
    let app = std::fs::read_dir(&volume).ok().and_then(|d| d.flatten().map(|e| e.path()).find(|p| p.extension().is_some_and(|e| e == "app")));
    let copied = app.is_some_and(|app| run("/usr/bin/ditto", &[app.as_ref(), new.as_ref()]));
    let _ = run("/usr/bin/hdiutil", &["detach".as_ref(), "-force".as_ref(), volume.as_ref()]);
    let _ = std::fs::remove_dir(&volume); // only an empty folder, never the contents of a volume still mounted
    if !copied { return Err("The app cannot be copied from the disk image.".into()) }
    if !run("/usr/bin/codesign", &["--verify".as_ref(), "--deep".as_ref(), new.as_ref()]) { return Err("The new app is damaged.".into()) }
    Ok(())
}
#[cfg(not(target_os = "macos"))]
fn prepare(down: &Path, new: &Path) -> Result<(), String> {
    #[cfg(unix)]
    std::fs::set_permissions(down, std::os::unix::fs::PermissionsExt::from_mode(0o755)).map_err(|e| e.to_string())?;
    std::fs::rename(down, new).map_err(|e| e.to_string())
}
/// Starts the new version so that it waits for this one to end, which it learns from its stdin pipe closing.
pub fn relaunch(program: &Path) -> std::io::Result<()> {
    use std::process::{Command, Stdio};
    let mut c = if cfg!(target_os = "macos") {
        let mut c = Command::new("/bin/sh");
        c.args(["-c", "cat >/dev/null; exec /usr/bin/open \"$0\""]).arg(program);
        c
    } else {
        let mut c = Command::new(program);
        c.arg(WAIT);
        // The old AppImage's variables would point the new one to a folder already unmounted.
        for v in ["APPIMAGE", "APPDIR", "ARGV0", "OWD", "LD_LIBRARY_PATH", "GTK_PATH", "GTK_EXE_PREFIX", "GTK_DATA_PREFIX", "GDK_PIXBUF_MODULE_FILE", "GIO_EXTRA_MODULES", "GSETTINGS_SCHEMA_DIR", "PYTHONHOME"] { if cfg!(target_os = "linux") { c.env_remove(v); } }
        c
    };
    let child = c.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
    std::mem::forget(child); // the pipe closes only when this process ends
    Ok(())
}
/// Must be the first thing the program does.
pub fn wait_for_old() {
    if !std::env::args().any(|a| a == WAIT) { return }
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || { let _ = std::io::stdin().read_to_end(&mut vec![]); let _ = tx.send(()); });
    let _ = rx.recv_timeout(Duration::from_secs(20));
    std::thread::sleep(Duration::from_millis(300)); // until the system releases the single-instance lock
}
