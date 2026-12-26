//! Videos on Linux. WebKitGTK gives them to GStreamer, which knows nothing about our “foto” protocol. Together with the media
//! framework Tauri packs a plugin that reads “asset://” files straight from the disk, so the window only has to learn where
//! the video is. The asset protocol of Tauri itself stays off, so only a player understands the address. The plugin would play any file the user
//! can read, therefore the policy in tauri.linux.conf.json lets the address in for media only and the window never makes one up.
use crate::library::Library;
use std::ffi::{OsStr, OsString};
use std::io;
use std::os::unix::{ffi::{OsStrExt, OsStringExt}, process::CommandExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

/// Must run before anything else, while there is only one thread.
pub fn prepare() {
    // WebKitGTK passes on only the kinds of addresses it knows and those listed here.
    unsafe { std::env::set_var("WEBKIT_GST_ALLOWED_URI_PROTOCOLS", "asset") }
    if std::env::var_os("APPDIR").is_none() { return }
    // The list of plugins must not mix with the one of the system, both would be rebuilt again and again.
    let cache = std::env::var_os("XDG_CACHE_HOME").map(PathBuf::from).filter(|p| p.is_absolute())
        .or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".cache")));
    if let Some(cache) = cache { unsafe { std::env::set_var("GST_REGISTRY_1_0", cache.join("cz.suplik.app/gstreamer.bin")) } }
}

/// Where the player finds the video. Only videos known to the library, by id, like in `video::play`.
pub fn address(lib: &Library, id: i64) -> Option<String> {
    let f = lib.files().file(id).filter(|f| lib.rules.is_video(&f.path))?;
    Path::new(&f.path).metadata().ok()?.is_file().then(|| url(&f.path))
}
fn url(path: &str) -> String {
    path.bytes().fold("asset://localhost".to_string(), |s, b| if b.is_ascii_alphanumeric() || b"/-_.~".contains(&b) { s + (b as char).encode_utf8(&mut [0; 4]) } else { s + &format!("%{b:02X}") })
}

/// Opens the file in the player of the system.
pub fn open(path: &str) -> io::Result<()> {
    let mut child = launch(&["xdg-open", path]).or_else(|_| launch(&["gio", "open", path]))?;
    std::thread::spawn(move || child.wait());
    Ok(())
}
fn launch(what: &[&str]) -> io::Result<Child> {
    let mut c = Command::new(what[0]);
    c.args(&what[1..]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).process_group(0).current_dir("/");
    // The player must use its own libraries and codecs, not the ones packed in the AppImage.
    if let Some(ours) = std::env::var_os("APPDIR") {
        for (k, v) in std::env::vars_os() {
            if let Some(v) = without(&v, &ours) { if v.is_empty() { c.env_remove(k) } else { c.env(k, v) }; }
        }
        for k in ["GTK_THEME", "WEBKIT_GST_ALLOWED_URI_PROTOCOLS", "GST_REGISTRY_1_0", "GST_REGISTRY_REUSE_PLUGIN_SCANNER"] { c.env_remove(k); }
    }
    c.spawn()
}
/// A list of paths without those inside `dir`; `None` when there are none. Empty items go too, they would mean the current folder.
fn without(list: &OsStr, dir: &OsStr) -> Option<OsString> {
    let inside = |p: &[u8]| p.strip_prefix(dir.as_bytes()).is_some_and(|rest| rest.is_empty() || rest[0] == b'/');
    let parts: Vec<&[u8]> = list.as_bytes().split(|b| *b == b':').collect();
    parts.iter().any(|p| inside(p)).then(|| OsString::from_vec(parts.into_iter().filter(|p| !p.is_empty() && !inside(p)).collect::<Vec<_>>().join(&b':')))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn addresses() {
        assert_eq!(url("/home/já/50 % #1?.mp4"), "asset://localhost/home/j%C3%A1/50%20%25%20%231%3F.mp4");
    }
    #[test]
    fn environment_for_other_programs() {
        let without = |list: &str| super::without(list.as_ref(), "/tmp/.mount_x".as_ref()).map(|s| s.into_string().unwrap());
        assert_eq!(without("/tmp/.mount_x/usr/bin:/usr/bin::/tmp/.mount_xy:/tmp/.mount_x:"), Some("/usr/bin:/tmp/.mount_xy".into()));
        assert_eq!(without("/tmp/.mount_x//usr/lib"), Some("".into()));
        for v in ["", "/usr/bin", "cs_CZ.UTF-8"] { assert_eq!(without(v), None) }
    }
}
