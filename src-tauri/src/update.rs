//! Aktualizace z GitHub Releases: ověřit podpis, stáhnout, zkontrolovat otisk, vyměnit program a znovu ho spustit.
//!
//! U každého vydání leží `aktualizace.json` a jeho podpis. Podepsat ho umí jen držitel klíče, takže ani kdo by
//! ovládl GitHub nebo síť, nepodstrčí vlastní program. Podepsaný soubor obsahuje i otisky všech verzí programu.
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
const KEY: &str = include_str!("../data/podpis.pub");
/// Argument, kterým nová verze pozná, že má počkat na konec té staré.
pub const WAIT: &str = "--po-aktualizaci";
const MAX_SIZE: u64 = 300 << 20;

#[derive(Deserialize, Serialize, Clone, Debug)]
pub struct Target { pub name: String, pub size: u64, pub sha256: String }
#[derive(Deserialize, Serialize, Clone, Debug)]
pub struct Manifest { pub version: String, #[serde(default)] pub notes: Vec<String>, pub files: HashMap<String, Target> }

/// Staženo a celkem bajtů, pro ukazatel průběhu.
pub static PROGRESS: Mutex<(u64, u64)> = Mutex::new((0, 0));

pub const fn os() -> &'static str {
    if cfg!(windows) { "windows" } else if cfg!(target_os = "macos") { "mac" } else { "linux" }
}
fn base() -> String {
    // Jen ve vývojovém sestavení jde vydání načíst odjinud.
    #[cfg(debug_assertions)]
    if let Ok(u) = std::env::var("SUPLIK_VYDANI") { return u }
    RELEASES.into()
}
fn get(url: &str) -> Result<ureq::Body, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .https_only(!cfg!(debug_assertions)).user_agent("Suplik")
        .tls_config(ureq::tls::TlsConfig::builder().provider(ureq::tls::TlsProvider::NativeTls).root_certs(ureq::tls::RootCerts::PlatformVerifier).build())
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
    let key: [u8; 32] = unhex(key).ok_or("Vadný klíč.")?;
    let sig: [u8; 64] = unhex(signature).ok_or("Vadný podpis.")?;
    VerifyingKey::from_bytes(&key).and_then(|k| k.verify_strict(data, &Signature::from_bytes(&sig))).map_err(|_| "Podpis aktualizace nesouhlasí.")?;
    let m: Manifest = serde_json::from_slice(data).map_err(|e| e.to_string())?;
    if parts(&m.version).is_none() || m.files.values().any(|f| f.name.contains(['/', '\\', ':']) || f.name.contains("..") || f.size > MAX_SIZE) {
        return Err("Popis aktualizace nemá očekávanou podobu.".into());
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

pub fn latest() -> Result<Manifest, String> {
    let url = format!("{}/latest/download/aktualizace.json", base());
    verify(KEY, &small(&url)?, &String::from_utf8_lossy(&small(&format!("{url}.sig"))?))
}

/// Co se vymění: soubor programu, na Macu celá složka .app.
#[derive(Debug, PartialEq)]
pub struct Place { pub current: PathBuf }
pub fn place() -> Result<Place, String> {
    let exe = if cfg!(target_os = "linux") { std::env::var_os("APPIMAGE").map(PathBuf::from).ok_or("Program neběží jako AppImage.")? } else { std::env::current_exe().map_err(|e| e.to_string())? };
    let current = if cfg!(target_os = "macos") { exe.ancestors().find(|p| p.extension().is_some_and(|e| e == "app")).ok_or("Program neběží jako aplikace.")?.to_path_buf() } else { exe };
    // macOS spouští čerstvě stažené aplikace z dočasné složky jen pro čtení, dokud se nepřesunou.
    if current.to_string_lossy().contains("/AppTranslocation/") { return Err("PRESUNOUT".into()) }
    let probe = beside(&current, "zkouska");
    File::create(&probe).map_err(|_| "Do složky s programem nejde zapisovat.")?;
    let _ = std::fs::remove_file(probe);
    Ok(Place { current })
}
/// Skrytý soubor hned vedle programu, tedy na stejném disku, aby výměna byla jen přejmenování.
fn beside(current: &Path, what: &str) -> PathBuf {
    current.with_file_name(format!(".{}.{what}", current.file_name().unwrap_or_default().to_string_lossy()))
}
/// Vymění program. Když druhý krok selže, vrátí ten původní.
pub fn swap(current: &Path, new: &Path) -> std::io::Result<()> {
    let old = beside(current, "stary");
    remove(&old);
    std::fs::rename(current, &old)?; // běžící program jde přejmenovat i ve Windows, přepsat ne
    std::fs::rename(new, current).inspect_err(|_| { let _ = std::fs::rename(&old, current); })
}
fn remove(p: &Path) { let _ = if p.is_dir() { std::fs::remove_dir_all(p) } else { std::fs::remove_file(p) }; }
/// Po úspěšném startu nové verze uklidí tu předchozí.
pub fn clean() {
    if let Ok(p) = place() { for what in ["stary", "novy", "stazeny"] { remove(&beside(&p.current, what)) } }
}
/// Zkopíruje data a cestou počítá otisk; nesouhlasící soubor smaže.
pub fn save(from: &mut dyn Read, to: &Path, t: &Target, mut progress: impl FnMut(u64)) -> Result<(), String> {
    let result = (|| {
        let (mut out, mut hash, mut done, mut buf) = (File::create(to).map_err(|e| e.to_string())?, Sha256::new(), 0u64, vec![0; 64 << 10]);
        loop {
            let n = from.read(&mut buf).map_err(|e| e.to_string())?;
            if n == 0 { break }
            done += n as u64;
            if done > t.size { return Err("Stažený soubor je větší, než má být.".to_string()) }
            hash.update(&buf[..n]);
            out.write_all(&buf[..n]).map_err(|e| e.to_string())?;
            progress(done);
        }
        out.sync_all().map_err(|e| e.to_string())?;
        if done != t.size || hex(&hash.finalize()) != t.sha256.to_lowercase() { return Err("Stažený soubor nesouhlasí s otiskem.".into()) }
        Ok(())
    })();
    if result.is_err() { remove(to) }
    result
}
/// Stáhne, ověří a vymění. Vrací cestu, kterou má nový program běžet.
pub fn install() -> Result<PathBuf, String> {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.try_lock().map_err(|_| "Aktualizace už běží.")?;
    let m = latest()?; // znovu a s podpisem, ne z toho, co drží okno
    if !newer(&m.version, env!("CARGO_PKG_VERSION")) { return Err("Není co aktualizovat.".into()) }
    let t = m.files.get(os()).ok_or("Pro tento systém nová verze zatím není.")?;
    let current = place()?.current;
    let (down, new) = (beside(&current, "stazeny"), beside(&current, "novy"));
    remove(&new);
    *PROGRESS.lock().unwrap() = (0, t.size);
    let mut body = get(&format!("{}/download/v{}/{}", base(), m.version, t.name))?;
    save(&mut body.as_reader(), &down, t, |n| PROGRESS.lock().unwrap().0 = n)?;
    prepare(&down, &new)?;
    swap(&current, &new).map_err(|e| format!("Program se nepovedlo vyměnit: {e}"))?;
    remove(&down);
    Ok(current)
}
#[cfg(target_os = "macos")]
fn prepare(down: &Path, new: &Path) -> Result<(), String> {
    let run = |c: &str, a: &[&std::ffi::OsStr]| std::process::Command::new(c).args(a).status().is_ok_and(|s| s.success());
    if !run("/usr/bin/ditto", &["-x".as_ref(), "-k".as_ref(), down.as_ref(), new.as_ref()]) { return Err("Stažený balíček nejde rozbalit.".into()) }
    let app = std::fs::read_dir(new).map_err(|e| e.to_string())?.flatten().map(|e| e.path()).find(|p| p.extension().is_some_and(|e| e == "app")).ok_or("V balíčku chybí aplikace.")?;
    if !run("/usr/bin/codesign", &["--verify".as_ref(), "--deep".as_ref(), app.as_ref()]) { return Err("Nová aplikace je poškozená.".into()) }
    let tmp = new.with_extension("rozbaleny");
    remove(&tmp);
    std::fs::rename(&app, &tmp).map_err(|e| e.to_string())?;
    remove(new);
    std::fs::rename(&tmp, new).map_err(|e| e.to_string())
}
#[cfg(not(target_os = "macos"))]
fn prepare(down: &Path, new: &Path) -> Result<(), String> {
    #[cfg(unix)]
    std::fs::set_permissions(down, std::os::unix::fs::PermissionsExt::from_mode(0o755)).map_err(|e| e.to_string())?;
    std::fs::rename(down, new).map_err(|e| e.to_string())
}
/// Spustí novou verzi tak, aby počkala, až tahle skončí: konec pozná podle zavřené roury na vstupu.
pub fn relaunch(program: &Path) -> std::io::Result<()> {
    use std::process::{Command, Stdio};
    let mut c = if cfg!(target_os = "macos") {
        let mut c = Command::new("/bin/sh");
        c.args(["-c", "cat >/dev/null; exec /usr/bin/open \"$0\""]).arg(program);
        c
    } else {
        let mut c = Command::new(program);
        c.arg(WAIT);
        // Proměnné staré AppImage by novou poslaly do její už odpojené složky.
        for v in ["APPIMAGE", "APPDIR", "ARGV0", "OWD", "LD_LIBRARY_PATH", "GTK_PATH", "GTK_EXE_PREFIX", "GTK_DATA_PREFIX", "GDK_PIXBUF_MODULE_FILE", "GIO_EXTRA_MODULES", "GSETTINGS_SCHEMA_DIR", "PYTHONHOME"] { if cfg!(target_os = "linux") { c.env_remove(v); } }
        c
    };
    let child = c.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
    std::mem::forget(child); // roura se zavře až s koncem tohoto procesu
    Ok(())
}
/// Volá se jako první věc v programu.
pub fn wait_for_old() {
    if !std::env::args().any(|a| a == WAIT) { return }
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || { let _ = std::io::stdin().read_to_end(&mut vec![]); let _ = tx.send(()); });
    let _ = rx.recv_timeout(Duration::from_secs(20));
    std::thread::sleep(Duration::from_millis(300)); // než systém uvolní zámek jediné spuštěné aplikace
}
