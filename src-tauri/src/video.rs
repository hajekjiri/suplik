//! Videos: what the file header says (date, place, length, size), a still for the grid, and pieces for the player.
//! A video can have gigabytes, so nothing here reads more than a small part of it.
use crate::{library::Library, meta};
use std::cell::OnceCell;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::time::UNIX_EPOCH;

/// `taken` is wall-clock time like in EXIF, `at` is latitude and longitude. Zeros mean unknown.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Info { pub taken: Option<i64>, pub at: Option<(f64, f64)>, pub ms: i64, pub w: i64, pub h: i64 }

/// The moving part of an iPhone live photo is about 3 s long.
const LIVE_MS: i64 = 5000;
/// Is it short enough to be the moving part of a live photo? The length of a cloud-only file is not known, so its size decides.
pub fn maybe_live(path: &str, ms: i64, size: i64, offline: bool) -> bool {
    let mov = path.len() > 4 && path.is_char_boundary(path.len() - 4) && path[path.len() - 4..].eq_ignore_ascii_case(".mov");
    mov && if ms > 0 { ms <= LIVE_MS } else { offline && size <= 12_000_000 }
}

// ---------- header ----------
/// An error means the disk did not give us the file; a video that says nothing is an empty `Info`.
pub fn read(path: &Path) -> std::io::Result<Info> {
    let file = File::open(path)?;
    let written = file.metadata().ok().and_then(|m| m.modified().ok()?.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs() as i64);
    Ok(parse(file, &path.file_name().unwrap_or_default().to_string_lossy(), written).unwrap_or_default())
}
/// The container is recognised by content, phones and programs do mix up extensions.
pub fn parse(file: impl Read + Seek, name: &str, written: i64) -> Option<Info> {
    let mut s = Src::new(file)?;
    let head: [u8; 12] = s.get(0, 12)?.try_into().ok()?;
    let mut info = if head.starts_with(b"RIFF") && head.ends_with(b"AVI ") { avi(&mut s)? }
        else if head.starts_with(&[0x1a, 0x45, 0xdf, 0xa3]) { matroska(&mut s, name, written)? }
        else { mp4(&mut s, name, written)? };
    info.taken = info.taken.filter(|t| (0..4_102_444_800).contains(t));
    Some(info)
}

/// Reads small pieces and refuses to go on when a damaged or malicious file asks for too many of them.
struct Src<R> { r: R, len: u64, buf: Vec<u8>, at: u64, left: u32 }
const PIECE: usize = 4096;
impl<R: Read + Seek> Src<R> {
    fn new(mut r: R) -> Option<Self> {
        let len = r.seek(SeekFrom::End(0)).ok()?;
        Some(Self { r, len, buf: vec![], at: 0, left: 300 })
    }
    fn get(&mut self, at: u64, n: usize) -> Option<&[u8]> {
        let end = at.checked_add(n as u64).filter(|e| *e <= self.len && n <= 16 * PIECE)?;
        if at < self.at || end > self.at + self.buf.len() as u64 {
            self.left = self.left.checked_sub(1)?;
            self.buf.resize((self.len - at).min(n.max(PIECE) as u64) as usize, 0);
            self.at = at;
            if self.r.seek(SeekFrom::Start(at)).and_then(|_| self.r.read_exact(&mut self.buf)).is_err() { self.buf.clear(); return None }
        }
        self.buf.get((at - self.at) as usize..)?.get(..n)
    }
    fn be(&mut self, at: u64, n: usize) -> Option<u64> { Some(self.get(at, n)?.iter().fold(0, |v, b| v << 8 | u64::from(*b))) }
    fn le32(&mut self, at: u64) -> Option<i64> { Some(u32::from_le_bytes(self.get(at, 4)?.try_into().ok()?).into()) }
    /// The whole content of a small atom.
    fn body(&mut self, a: &Atom) -> Option<&[u8]> { self.get(a.at, (a.end - a.at).min(16 * PIECE as u64) as usize) }

    /// Atoms inside `within`, up to and including the first one of the kind `last`.
    fn atoms(&mut self, within: &Atom, last: &[u8; 4]) -> Vec<Atom> {
        let (mut out, mut at) = (vec![], within.at);
        while out.len() < 5000 && let Some(a) = self.atom(at, within.end) {
            at = a.end;
            let found = a.kind == *last;
            out.push(a);
            if found { break }
        }
        out
    }
    fn atom(&mut self, at: u64, end: u64) -> Option<Atom> {
        let room = end.checked_sub(at)?;
        let kind = self.get(at.checked_add(4)?, 4)?.try_into().ok()?;
        let (size, head) = match self.be(at, 4)? { 0 => (room, 8), 1 => (self.be(at + 8, 8)?, 16), n => (n, 8) };
        (size >= head && size <= room).then(|| Atom { kind, at: at + head, end: at + size })
    }
    fn child(&mut self, within: &Atom, kind: &[u8; 4]) -> Option<Atom> { self.atoms(within, kind).pop().filter(|a| a.kind == *kind) }
}
struct Atom { kind: [u8; 4], at: u64, end: u64 }

fn mp4(s: &mut Src<impl Read + Seek>, name: &str, written: i64) -> Option<Info> {
    let file = Atom { kind: *b"file", at: 0, end: s.len };
    let moov = s.child(&file, b"moov")?;
    let mut info = Info::default();
    let (mut created, mut said) = (0, None);
    for a in s.atoms(&moov, b"\0\0\0\0") {
        match &a.kind {
            b"mvhd" => {
                // Version 1 has 64-bit times.
                let (c, scale, long) = if s.be(a.at, 1)? == 1 { (s.be(a.at + 4, 8)?, s.be(a.at + 20, 4)?, s.be(a.at + 24, 8)?) } else { (s.be(a.at + 4, 4)?, s.be(a.at + 12, 4)?, s.be(a.at + 16, 4)?) };
                created = c;
                if scale > 0 && long != 0xffff_ffff { info.ms = i64::try_from(u128::from(long) * 1000 / u128::from(scale)).ok().filter(|ms| *ms < 1_000_000_000).unwrap_or(0) }
            }
            b"trak" => if let Some(t) = s.child(&a, b"tkhd") {
                let m = t.at + if s.be(t.at, 1)? == 1 { 52 } else { 40 };
                let (turned, w, h) = (s.be(m, 4)? == 0, s.be(m + 36, 2)? as i64, s.be(m + 40, 2)? as i64);
                if w * h > info.w * info.h { (info.w, info.h) = if turned { (h, w) } else { (w, h) } }
            },
            b"meta" => apple(s, &a, &mut said, &mut info.at),
            b"udta" => for u in s.atoms(&a, b"\0\0\0\0") {
                // Text here starts with its length and language.
                let text = |s: &mut Src<_>| Some(String::from_utf8_lossy(s.body(&u)?.get(4..)?).into_owned());
                match &u.kind {
                    b"\xa9xyz" => info.at = info.at.or_else(|| iso_place(&text(s)?)),
                    b"meta" => apple(s, &u, &mut said, &mut info.at), // some programs put it here
                    b"\xa9day" => said = said.or_else(|| iso_date(&text(s)?)),
                    _ => {}
                }
            },
            _ => {}
        }
    }
    // Seconds since 1904, but some devices count from 1970.
    let unix = i64::try_from(created).ok().filter(|c| *c > 0).map(|c| if c > 2_082_844_800 { c - 2_082_844_800 } else { c });
    info.taken = said.or_else(|| Some(wall_clock(unix?, name, written, info.ms)));
    Some(info)
}
/// What an iPhone says about date and place wins over the less exact fields.
fn apple(s: &mut Src<impl Read + Seek>, meta: &Atom, said: &mut Option<i64>, at: &mut Option<(f64, f64)>) {
    for (key, value) in named_values(s, meta).unwrap_or_default() {
        match &*key {
            "com.apple.quicktime.creationdate" => *said = iso_date(&value).or(*said),
            "com.apple.quicktime.location.ISO6709" => *at = iso_place(&value).or(*at),
            _ => {}
        }
    }
}
/// Names and values that iPhones and Macs write into `meta`: a list of names, then values pointing to them by number.
fn named_values(s: &mut Src<impl Read + Seek>, meta: &Atom) -> Option<Vec<(String, String)>> {
    // In MP4 a version comes before the content, in QuickTime it does not.
    let at = if s.get(meta.at + 4, 4)? == b"hdlr" { meta.at } else { meta.at + 4 };
    let meta = Atom { kind: *b"meta", at, end: meta.end };
    let keys = s.child(&meta, b"keys")?;
    let b = s.body(&keys)?;
    let (mut names, mut i) = (vec![], 8);
    while let Some(size) = b.get(i..i + 4).map(|n| u32::from_be_bytes(n.try_into().unwrap()) as usize) && size >= 8 && let Some(name) = i.checked_add(size).and_then(|e| b.get(i + 8..e)) {
        names.push(String::from_utf8_lossy(name).into_owned());
        i += size;
    }
    let list = s.child(&meta, b"ilst")?;
    let mut out = vec![];
    for item in s.atoms(&list, b"\0\0\0\0") {
        let Some(name) = (u32::from_be_bytes(item.kind) as usize).checked_sub(1).and_then(|i| names.get(i)) else { continue };
        if let Some(data) = s.child(&item, b"data") && data.end - data.at < 1000 && let Some(v) = s.body(&data).and_then(|b| b.get(8..)) {
            out.push((name.clone(), String::from_utf8_lossy(v).into_owned()));
        }
    }
    Some(out)
}
fn avi(s: &mut Src<impl Read + Seek>) -> Option<Info> {
    if s.get(24, 4)? != b"avih" { return None }
    Some(Info { ms: s.le32(32)?.checked_mul(s.le32(48)?)? / 1000, w: s.le32(64)?, h: s.le32(68)?, ..Info::default() })
}
/// MKV and WebM. The interesting parts are at the start; the walk ends at the first picture data.
fn matroska(s: &mut Src<impl Read + Seek>, name: &str, written: i64) -> Option<Info> {
    let mut info = Info::default();
    let (mut at, mut scale, mut long, mut created) = (0, 1_000_000, 0.0, None);
    while let Some((id, body, end)) = element(s, at) {
        let n = end.saturating_sub(body).min(8) as usize;
        at = match id {
            0x1f43b675 => break,
            0x18538067 | 0x1549a966 | 0x1654ae6b | 0xae | 0xe0 => body, // containers, go inside
            _ => end,
        };
        match id {
            0x2ad7b1 => scale = s.be(body, n)?,
            0x4489 => { let v = s.be(body, n)?; long = if n == 4 { f32::from_bits(v as u32).into() } else { f64::from_bits(v) } }
            0x4461 => created = Some(s.be(body, n)? as i64 / 1_000_000_000 + 978_307_200),
            0xb0 if info.w == 0 => info.w = s.be(body, n)? as i64,
            0xba if info.h == 0 => info.h = s.be(body, n)? as i64,
            _ => {}
        }
    }
    let ms = long * scale as f64 / 1e6;
    if (0.0..1e9).contains(&ms) { info.ms = ms as i64 }
    info.taken = created.filter(|c| *c > 0).map(|c| wall_clock(c, name, written, info.ms));
    Some(info)
}
/// Id, start of the content and its end; an unknown size reaches to the end of the file.
fn element(s: &mut Src<impl Read + Seek>, at: u64) -> Option<(u64, u64, u64)> {
    let n = s.be(at, 1)?.to_be_bytes()[7].leading_zeros() as usize + 1;
    if n > 4 { return None }
    let id = s.be(at, n)?;
    let at = at + n as u64;
    let first = s.be(at, 1)? as u8;
    let n = first.leading_zeros() as usize + 1;
    if n > 8 { return None }
    let max = (1u64 << (7 * n)) - 1;
    let (size, body) = (s.be(at, n)? & max, at + n as u64);
    Some((id, body, if size == max { s.len } else { body.checked_add(size)? }))
}

// ---------- time and place ----------
thread_local! { static CLOCK: OnceCell<Option<rusqlite::Connection>> = const { OnceCell::new() } }
/// From UTC to the wall clock of this computer, summer time included. SQLite knows how on every system.
pub fn local(t: i64) -> i64 {
    CLOCK.with(|c| c.get_or_init(|| rusqlite::Connection::open_in_memory().ok()).as_ref()
        .and_then(|c| c.prepare_cached("SELECT CAST(strftime('%s', ?, 'unixepoch', 'localtime') AS INTEGER)").ok()?.query_row([t], |r| r.get(0)).ok())).unwrap_or(t)
}
/// Photos carry the wall-clock time, videos usually UTC. To end up next to each other, videos are moved to the wall clock.
fn wall_clock(t: i64, name: &str, written: i64, ms: i64) -> i64 {
    // Phones put the wall clock into the name. It is right even for a trip to another time zone, which differs by whole quarters of an hour.
    if let Some(n) = date_in(name) {
        let zone = (n - t + 450).div_euclid(900) * 900;
        if zone != 0 && zone.abs() <= 14 * 3600 && (n - t - zone).abs() <= 120 { return n }
    }
    // Some cameras write the wall clock even here. The time the file was written gives them away.
    let (near, ours, file) = (ms / 1000 + 120, local(t), local(written));
    if (file - t).abs() <= near && (file - ours).abs() > near { t } else { ours }
}
/// “VID_20240714_183005.mp4”
fn date_in(name: &str) -> Option<i64> {
    name.as_bytes().windows(15).find_map(|w| {
        let digits = |r: &[u8]| r.iter().all(u8::is_ascii_digit);
        if !digits(&w[..8]) || !b"_-".contains(&w[8]) || !digits(&w[9..]) { return None }
        meta::parse_date(&[&w[..4], b":", &w[4..6], b":", &w[6..8], b" ", &w[9..11], b":", &w[11..13], b":", &w[13..]].concat())
    })
}
/// “2024-07-14T18:30:05+0200” is already the wall clock of the place; only “Z” at the end means UTC.
fn iso_date(s: &str) -> Option<i64> {
    let b = s.as_bytes().get(..19).filter(|b| b[10] == b'T')?;
    let t = meta::parse_date(&b.iter().map(|c| match c { b'-' => b':', b'T' => b' ', c => *c }).collect::<Vec<_>>())?;
    Some(if s.trim_end_matches('\0').ends_with('Z') { local(t) } else { t })
}
/// “+50.0870+014.4210+200.000/”: latitude, longitude and maybe height.
fn iso_place(s: &str) -> Option<(f64, f64)> {
    let next = |s: &str| s.get(1..)?.find(['+', '-', '/', '\0']).map(|i| i + 1);
    let (lat, rest) = s.split_at_checked(next(s)?)?;
    let (lat, lon) = (lat.parse::<f64>().ok()?, rest.get(..next(rest).unwrap_or(rest.len()))?.parse::<f64>().ok()?);
    (lat.abs() <= 90.0 && lon.abs() <= 180.0).then_some((lat, lon))
}

// ---------- playing ----------
/// One answer never carries more, the player asks for the next piece itself.
pub const CHUNK: u64 = 2 << 20;
/// WebKit wants WebM in one go, without asking for a range. A piece would look like a shorter video, so it is all or nothing.
const WHOLE: u64 = 64 << 20;
pub struct Part { pub status: u16, pub mime: &'static str, pub range: Option<String>, pub body: Vec<u8> }

/// Serves “/play/12”. Only videos known to the library, by id, like thumbnails.
pub fn play(lib: &Library, path: &str, range: Option<&str>) -> Part {
    let no = |status, range| Part { status, mime: "text/plain", range, body: vec![] };
    let file = path.strip_prefix("/play/").and_then(|id| id.parse().ok()).and_then(|id| lib.files().file(id)).filter(|f| lib.rules.is_video(&f.path));
    let Some((mut f, len, mime)) = file.and_then(|f| { let o = File::open(&f.path).ok()?; let m = o.metadata().ok()?; m.is_file().then(|| (o, m.len(), mime(&f.path))) }) else { return no(404, None) };
    if range.is_none() {
        let mut body = vec![];
        return if len > WHOLE { no(413, None) } else if f.take(WHOLE).read_to_end(&mut body).is_err() { no(404, None) } else { Part { status: 200, mime, range: None, body } };
    }
    let Some((from, to)) = piece(range, len) else { return no(416, Some(format!("bytes */{len}"))) };
    let mut body = Vec::with_capacity((to - from) as usize);
    if f.seek(SeekFrom::Start(from)).and_then(|_| f.take(to - from).read_to_end(&mut body)).is_err() || body.is_empty() { return no(404, None) }
    Part { status: 206, mime, range: Some(format!("bytes {from}-{}/{len}", from + body.len() as u64 - 1)), body }
}
/// Which bytes to send, the end not included. `None` means there is nothing at that place.
/// A range nobody understands is answered from the start.
pub fn piece(range: Option<&str>, len: u64) -> Option<(u64, u64)> {
    let (from, to) = match range.and_then(|r| r.trim().strip_prefix("bytes=")?.split(',').next()?.trim().split_once('-')) {
        None => (0, len),
        Some(("", last)) => (len.saturating_sub(last.parse().ok()?), len),
        Some((from, "")) => (from.parse().ok()?, len),
        Some((from, to)) => (from.parse().ok()?, to.parse::<u64>().ok()?.saturating_add(1).min(len)),
    };
    (from < to).then(|| (from, to.min(from + CHUNK)))
}
fn mime(path: &str) -> &'static str {
    match path.rsplit('.').next().unwrap_or("").to_ascii_lowercase().as_str() {
        // Chromium plays MOV too, but only when it does not know it is one.
        "mov" if cfg!(target_os = "macos") => "video/quicktime",
        "3gp" => "video/3gpp", "webm" => "video/webm", "avi" => "video/x-msvideo", "mkv" => "video/x-matroska", "wmv" => "video/x-ms-wmv",
        "mts" | "m2ts" => "video/mp2t", "mpg" | "mpeg" => "video/mpeg", _ => "video/mp4",
    }
}

// ---------- still ----------
/// A picture from the start of the video. The system makes it (macOS and Windows), HEVC we can do ourselves; otherwise the window draws a tile.
#[cfg(target_os = "macos")]
pub fn still(p: &Path, size: u32) -> Option<Vec<u8>> { av::still(p, size) }
#[cfg(not(target_os = "macos"))]
pub fn still(p: &Path, size: u32) -> Option<Vec<u8>> { crate::thumbs::system::thumbnail(p, size).or_else(|| crate::thumbs::finish(crate::hevc::still(p)?.into(), size, 1)) }

#[cfg(target_os = "macos")]
mod av {
    use core_foundation::{base::{CFRelease, TCFType}, url::CFURL};
    use std::ffi::{CStr, c_char, c_void};
    type Id = *mut c_void;
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Time { value: i64, scale: i32, flags: u32, epoch: i64 }
    #[repr(C)]
    struct Size { w: f64, h: f64 }
    #[link(name = "objc")]
    unsafe extern "C" {
        fn objc_getClass(name: *const c_char) -> Id;
        fn sel_registerName(name: *const c_char) -> *const c_void;
        fn objc_msgSend();
        fn objc_autoreleasePoolPush() -> Id;
        fn objc_autoreleasePoolPop(pool: Id);
    }
    #[link(name = "AVFoundation", kind = "framework")]
    unsafe extern "C" {}
    /// Sends a message with exactly these argument types; the plain C declaration must never be called directly.
    macro_rules! send {
        ($to:expr, $sel:literal $(, $arg:expr => $t:ty)* ; $ret:ty) => {
            std::mem::transmute::<unsafe extern "C" fn(), unsafe extern "C" fn(Id, *const c_void $(, $t)*) -> $ret>(objc_msgSend)($to, sel_registerName(($sel as &CStr).as_ptr()) $(, $arg)*)
        };
    }
    pub fn still(p: &std::path::Path, size: u32) -> Option<Vec<u8>> {
        let url = CFURL::from_path(p, false)?;
        unsafe {
            let pool = objc_autoreleasePoolPush();
            let img = image(url.as_concrete_TypeRef() as Id, size.into());
            let out = if img.is_null() { None } else { crate::thumbs::system::jpeg(img) };
            if !img.is_null() { CFRelease(img) }
            objc_autoreleasePoolPop(pool);
            out
        }
    }
    unsafe fn image(url: Id, size: f64) -> *const c_void {
        unsafe {
            let asset = send!(objc_getClass(c"AVURLAsset".as_ptr()), c"URLAssetWithURL:options:", url => Id, std::ptr::null_mut() => Id; Id);
            if asset.is_null() { return std::ptr::null() }
            let maker = send!(objc_getClass(c"AVAssetImageGenerator".as_ptr()), c"assetImageGeneratorWithAsset:", asset => Id; Id);
            if maker.is_null() { return std::ptr::null() }
            send!(maker, c"setAppliesPreferredTrackTransform:", true => bool; ());
            send!(maker, c"setMaximumSize:", Size { w: size, h: size } => Size; ());
            // The very first picture is often black or blurred. With the default tolerance the nearest key frame is taken, which is fast.
            let at = Time { value: 1, scale: 1, flags: 1, epoch: 0 };
            send!(maker, c"copyCGImageAtTime:actualTime:error:", at => Time, std::ptr::null_mut() => *mut Time, std::ptr::null_mut() => *mut Id; *const c_void)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    fn atom(kind: &[u8; 4], body: &[u8]) -> Vec<u8> { [&(body.len() as u32 + 8).to_be_bytes(), &kind[..], body].concat() }
    fn mvhd(created: u32, ms: u32) -> Vec<u8> { atom(b"mvhd", &[&[0; 4][..], &created.to_be_bytes(), &[0; 4], &1000u32.to_be_bytes(), &ms.to_be_bytes(), &[0; 80]].concat()) }
    fn track(w: u16, h: u16, turned: bool) -> Vec<u8> {
        let mut b = vec![0; 84];
        if turned { b[45] = 1 } else { b[41] = 1 }
        b[76..78].copy_from_slice(&w.to_be_bytes()); b[80..82].copy_from_slice(&h.to_be_bytes());
        atom(b"trak", &atom(b"tkhd", &b))
    }
    fn apple_meta(pairs: &[(&str, &str)]) -> Vec<u8> {
        let keys: Vec<u8> = pairs.iter().flat_map(|(k, _)| atom(b"mdta", k.as_bytes())).collect();
        let list: Vec<u8> = pairs.iter().enumerate().flat_map(|(i, (_, v))| atom(&(i as u32 + 1).to_be_bytes(), &atom(b"data", &[&[0, 0, 0, 1, 0, 0, 0, 0], v.as_bytes()].concat()))).collect();
        atom(b"meta", &[atom(b"hdlr", &[0; 25]), atom(b"keys", &[&[0; 4][..], &(pairs.len() as u32).to_be_bytes(), &keys].concat()), atom(b"ilst", &list)].concat())
    }
    fn movie(parts: &[Vec<u8>]) -> Vec<u8> { [atom(b"ftyp", b"qt  \0\0\0\0"), atom(b"mdat", &[7; 9000]), atom(b"moov", &parts.concat())].concat() }
    const T: i64 = 1_720_974_605; // 14 July 2024 16:30:05 UTC
    const MAC: u32 = (T + 2_082_844_800) as u32;

    #[test]
    fn iphone_video() {
        let b = movie(&[mvhd(MAC, 12_345), track(1920, 1080, true), track(0, 0, false), apple_meta(&[("com.apple.quicktime.location.ISO6709", "+50.0870+014.4210+200.000/"), ("com.apple.quicktime.creationdate", "2024-07-14T18:30:05+0200")])]);
        assert_eq!(parse(Cursor::new(b), "IMG_1.MOV", 0).unwrap(), Info { taken: Some(1_720_981_805), at: Some((50.087, 14.421)), ms: 12_345, w: 1080, h: 1920 });
    }
    #[test]
    fn times_of_other_devices() {
        let taken = |created, name: &str, written| parse(Cursor::new(movie(&[mvhd(created, 1000)])), name, written).unwrap().taken;
        assert_eq!(taken(MAC, "a.mp4", 0), Some(local(T)));
        assert_eq!(taken(T as u32, "a.mp4", 0), Some(local(T))); // counted from 1970
        assert_eq!(taken(0, "a.mp4", T), None);
        assert_eq!(taken(MAC, "VID_20240714_233005.mp4", T), Some(T + 7 * 3600)); // a trip to Thailand
        assert_eq!(taken(MAC, "20240101_120000.mp4", 0), Some(local(T))); // an unrelated date in the name
        // A camera that wrote its wall clock instead of UTC: the file was written at the same wall-clock time.
        let wall = (local(T) + 2_082_844_800) as u32;
        assert_eq!(taken(wall, "GOPR0001.MP4", T), Some(local(T)));
    }
    #[test]
    fn places_and_dates_as_text() {
        assert_eq!(iso_place("-33.8688+151.2093/"), Some((-33.8688, 151.2093)));
        assert_eq!(iso_place("+50.1-014.5"), Some((50.1, -14.5)));
        for bad in ["", "+", "+/", "50", "+99+014/", "+5005.2+01426.4/", "+é+é/", "+nan+nan/"] { assert_eq!(iso_place(bad), None, "{bad}") }
        for bad in ["", "2024-07-14", "2024-07-14 18:30:05", "éééééééééééééééééé"] { assert_eq!(iso_date(bad), None, "{bad}") }
    }
    /// Every cut and many changed bytes: it must neither panic nor read for ages.
    #[test]
    fn damaged_files_do_no_harm() {
        let good = movie(&[mvhd(MAC, 5000), track(640, 480, false), apple_meta(&[("com.apple.quicktime.creationdate", "2024-07-14T18:30:05+0200")]), atom(b"udta", &atom(b"\xa9xyz", b"\0\x12\x15\xc7+50.0870+014.4210/"))]);
        assert!(parse(Cursor::new(&good), "", 0).unwrap().at.is_some());
        for end in 0..good.len() { let _ = parse(Cursor::new(&good[..end]), "", 0); }
        for i in 9000..good.len() { for v in [0, 1, 0x7f, 0xff] { let mut b = good.clone(); b[i] = v; let _ = parse(Cursor::new(b), "", 0); } }
        // A long atom of the largest size, and a million empty ones.
        let huge = [&1u32.to_be_bytes()[..], b"free", &u64::MAX.to_be_bytes(), &[0; 64]].concat();
        assert!(parse(Cursor::new(huge), "", 0).is_none());
        let many = [0, 0, 0, 8, b'f', b'r', b'e', b'e'].repeat(1_000_000);
        assert!(parse(Cursor::new(many), "", 0).is_none());
        assert!(parse(Cursor::new([&[0x1a, 0x45, 0xdf, 0xa3][..], &[0x80; 100_000]].concat()), "", 0).is_some());
        for head in [&b"RIFF\xff\xff\xff\xffAVI LIST"[..], &[0x1a, 0x45, 0xdf, 0xa3], b"", b"not a video at all"] { let _ = parse(Cursor::new([head, &[0xff; 300]].concat()), "", 0); }
    }
    #[test]
    fn pieces() {
        let len = 5 * CHUNK;
        assert_eq!(piece(Some("bytes=0-1"), len), Some((0, 2)));
        assert_eq!(piece(Some("bytes=0-"), len), Some((0, CHUNK)));
        assert_eq!(piece(None, len), Some((0, CHUNK)));
        assert_eq!(piece(None, 10), Some((0, 10)));
        assert_eq!(piece(Some("bytes=7-99999999999"), 10), Some((7, 10)));
        assert_eq!(piece(Some("bytes=-3"), 10), Some((7, 10)));
        assert_eq!(piece(Some("bytes=-30"), 10), Some((0, 10)));
        assert_eq!(piece(Some(&format!("bytes={}-", len - 1)), len), Some((len - 1, len)));
        assert_eq!(piece(Some(&format!("bytes=5-{}", u64::MAX)), 10), Some((5, 10)));
        for bad in ["bytes=10-", "bytes=10-20", "bytes=5-2", "bytes=x-", "bytes=--1", "bytes=-0", "bytes=99999999999999999999-"] { assert_eq!(piece(Some(bad), 10), None, "{bad}") }
        assert_eq!(piece(Some("bytes=0-"), 0), None);
        assert_eq!(piece(None, 0), None);
    }
    #[test]
    fn live_photo_candidates() {
        assert!(maybe_live("/a/IMG_1.MOV", 2900, 3_000_000, false));
        assert!(maybe_live("/a/IMG_1.mov", 0, 3_000_000, true));
        for (p, ms, size, offline) in [("/a/IMG_1.MOV", 9000, 3, false), ("/a/IMG_1.MOV", 0, 3, false), ("/a/IMG_1.mp4", 2900, 3, false), ("/a/IMG_1.MOV", 0, 90_000_000, true), ("mov", 1, 1, false), ("žžž", 1, 1, false)] { assert!(!maybe_live(p, ms, size, offline)) }
    }
}
