//! Rules: what is a photo or a video, which folders are skipped and which tag a folder suggests.
//! Paths are handled as text and the system is passed in, so Windows behaviour can be tested on a Mac too.
use std::collections::HashSet;
use std::path::Path;
use std::sync::LazyLock;
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Os { Windows, Mac, Linux }

pub const fn this_os() -> Os {
    if cfg!(windows) { Os::Windows } else if cfg!(target_os = "macos") { Os::Mac } else { Os::Linux }
}

const WEB: &[&str] = &["jpg", "jpeg", "jfif", "png", "gif", "webp", "avif", "bmp"];
const NATIVE: &[&str] = &["heic", "heif", "tif", "tiff", "dng", "cr2", "cr3", "nef", "arw", "raf", "orf", "rw2"];
/// Without “ts”: on disk that is mostly source code.
const VIDEO: &[&str] = &["mp4", "mov", "m4v", "3gp", "webm", "avi", "mkv", "mts", "m2ts", "wmv", "mpg", "mpeg"];
const SKIP_ANYWHERE: &[&str] = &["node_modules", "__pycache__", "$recycle.bin", "system volume information", "appdata", "backups.backupdb"];
const SKIP_WIN_ROOT: &[&str] = &["windows", "windows.old", "program files", "program files (x86)", "programdata", "recovery", "perflogs", "msocache", "$windows.~bt", "$windows.~ws", "$winreagent"];
const SKIP_PACKAGE: &[&str] = &[".app", ".photoslibrary", ".bundle", ".framework", ".lrdata", ".xcassets"];

/// Folders whose name says nothing about the content; their parent is tried instead.
static GENERIC: LazyLock<HashSet<&str>> = LazyLock::new(|| {
    "dcim|camera|camera roll|fotoaparat|pictures|photos|images|image|img|obrazky|video|videa|videos|movies|fotky|fotografie|desktop|plocha|documents|dokumenty|downloads|stazene|stazene soubory|onedrive|dropbox|export|jpg|jpeg|raw|public|shared|mobile|new folder|nova slozka|untitled folder|temp|tmp"
        .split('|').collect()
});

/// Text without diacritics and in lower case, so that “jizni” finds “Jižní”.
pub fn fold(s: &str) -> String {
    s.nfd().filter(|c| !is_combining_mark(*c)).collect::<String>().to_lowercase().trim().to_string()
}
pub fn nfc(s: &str) -> String { s.nfc().collect() }

/// For code that has only the file, not the rules of the system.
pub fn has_video_ext(p: &Path) -> bool { p.extension().and_then(|e| e.to_str()).is_some_and(|e| VIDEO.contains(&&*e.to_ascii_lowercase())) }
/// A folder synchronised to a cloud: its path, the name people know, and the folders inside it.
#[derive(Debug, PartialEq)]
pub struct Cloud<'a> { pub root: &'a str, pub name: String, pub rest: Vec<&'a str> }

#[derive(Clone)]
pub struct Rules { pub os: Os, pub home: String }

impl Rules {
    pub fn new(os: Os, home: &str) -> Self { Self { os, home: home.into() } }
    pub fn sep(&self) -> char { if self.os == Os::Windows { '\\' } else { '/' } }

    /// Key for comparing paths: unifies diacritics, and on Windows and macOS letter case as well.
    pub fn key(&self, p: &str) -> String {
        if p.is_ascii() { return if self.os == Os::Linux { p.into() } else { p.to_ascii_lowercase() } }
        let n = nfc(p);
        if self.os == Os::Linux { n } else { n.to_lowercase() }
    }
    pub fn under(&self, root: &str, p: &str) -> bool { self.under_key(&self.key(root), &self.key(p)) }
    pub fn under_key(&self, root: &str, p: &str) -> bool {
        p.strip_prefix(root).is_some_and(|rest| rest.is_empty() || root.ends_with(self.sep()) || rest.starts_with(self.sep()))
    }
    pub fn name<'a>(&self, p: &'a str) -> &'a str { p.rsplit(self.sep()).next().unwrap_or(p) }
    pub fn parent<'a>(&self, p: &'a str) -> Option<&'a str> {
        let i = p.trim_end_matches(self.sep()).rfind(self.sep())?;
        let root_len = if self.os == Os::Windows { 3 } else { 1 };
        if p.len() <= root_len { return None }
        Some(if i < root_len { &p[..root_len.min(p.len())] } else { &p[..i] })
    }
    /// The cloud a folder belongs to. Deleting a file there deletes it from the cloud and from other devices too.
    pub fn cloud<'a>(&self, dir: &'a str) -> Option<Cloud<'a>> {
        let (mut end, mut above) = (0, String::new());
        for (i, part) in dir.split(self.sep()).enumerate() {
            end += part.len() + usize::from(i > 0);
            let f = fold(part);
            let provider = above == "cloudstorage"; // ~/Library/CloudStorage/OneDrive-Personal, GoogleDrive-jana@example.com
            let name = match &*f {
                "onedrive-personal" => "OneDrive".into(),
                // “OneDrive - Company” in Windows, “OneDrive-Company” on a Mac
                _ if f == "onedrive" || f.starts_with("onedrive - ") || provider && f.starts_with("onedrive-") => nfc(part),
                "mobile documents" | "icloud drive" | "iclouddrive" => "iCloud Drive".into(),
                "icloud photos" | "icloudphotos" => "iCloud Photos".into(),
                _ if f == "dropbox" || f.starts_with("dropbox (") => nfc(part),
                "google drive" | "googledrive" => "Google Drive".into(),
                _ if provider && f.starts_with("googledrive-") => "Google Drive".into(),
                // Google Drive in Windows is a disk of its own: G:\My Drive
                "my drive" | "muj disk" if self.os == Os::Windows && i == 1 => "Google Drive".into(),
                _ if provider && !f.is_empty() => nfc(part.split('-').next().unwrap_or(part)),
                _ => { above = f; continue }
            };
            let rest = dir[end..].split(self.sep()).filter(|p| !p.is_empty() && !["com~apple~clouddocs", "my drive", "muj disk"].contains(&&*fold(p))).collect();
            return Some(Cloud { root: &dir[..end], name, rest });
        }
        None
    }
    fn ext(&self, p: &str) -> String {
        self.name(p).rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default()
    }
    pub fn is_photo(&self, p: &str) -> bool {
        let e = self.ext(p);
        !self.name(p).starts_with('.') && (WEB.contains(&&*e) || NATIVE.contains(&&*e))
    }
    pub fn is_video(&self, p: &str) -> bool { !self.name(p).starts_with('.') && VIDEO.contains(&&*self.ext(p)) }
    /// Everything that belongs in the drawer.
    pub fn is_media(&self, p: &str) -> bool { self.is_photo(p) || self.is_video(p) }
    /// Can the window display the file directly, or must it be converted first?
    pub fn web_displayable(&self, p: &str) -> bool { WEB.contains(&&*self.ext(p)) }

    pub fn skip_dir(&self, dir: &str) -> bool {
        let name = self.name(dir).to_lowercase();
        if name.starts_with('.') || SKIP_ANYWHERE.contains(&&*name) || SKIP_PACKAGE.iter().any(|s| name.ends_with(s)) { return true }
        match self.os {
            Os::Windows => SKIP_WIN_ROOT.contains(&&*name) && self.parent(dir).is_some_and(|p| p.len() <= 3),
            Os::Mac => name == "library" && self.parent(dir).is_some_and(|p| self.key(p) == self.key(&self.home)),
            Os::Linux => false,
        }
    }
    /// Is the path inside some root, without crossing a skipped or hidden folder?
    pub fn included(&self, p: &str, roots: &[String], excluded: &[String], is_dir: bool) -> bool {
        if excluded.iter().any(|e| self.under(e, p)) { return false }
        roots.iter().any(|root| {
            if !self.under(root, p) { return false }
            let root = self.key(root);
            let mut dir = if is_dir { Some(p) } else { self.parent(p) };
            while let Some(d) = dir {
                if self.key(d) == root { return true }
                if self.skip_dir(d) { return false }
                dir = self.parent(d);
            }
            false
        })
    }
    fn generic(&self, name: &str) -> bool {
        let f = fold(name);
        let camera = f.len() >= 6 && f.is_ascii() && f[..3].bytes().all(|b| b.is_ascii_digit())
            && f[3..].trim_end_matches(|c: char| c.is_ascii_digit()).len() <= 5
            && f[3..].bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
        GENERIC.contains(&*f) || camera || f.chars().all(|c| c.is_ascii_digit() || " ._-".contains(c))
    }
    pub fn suggest(&self, file: &str) -> String {
        let home = self.key(&self.home);
        let mut dir = self.parent(file);
        while let Some(d) = dir {
            let Some(up) = self.parent(d) else { break };
            let top = self.key(up);
            if self.key(d) == home || self.cloud(d).is_some_and(|c| c.rest.is_empty()) || top == "/users" || top == "/volumes" || (top.len() == 8 && top.ends_with(":\\users")) { break }
            let name = self.name(d);
            if !self.generic(name) { return nfc(name).trim().to_string() }
            dir = Some(up);
        }
        String::new()
    }
}
