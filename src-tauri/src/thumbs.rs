//! Thumbnails: create once, store on disk, then just serve.
use crate::{db::FileRow, library::{Library, threads}, meta, raw, rules, turn, video};
use image::{DynamicImage, ImageReader, RgbImage, codecs::jpeg::JpegEncoder, imageops::FilterType, metadata::Orientation};
use rayon::prelude::*;
use std::fs::File;
use std::io::{BufReader, Cursor, Read, Seek};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};

const SIZE: u32 = 480;
const LARGE: u32 = 2560;

/// A job gets `true` when fast scrolling means its turn will never come.
type Job = Box<dyn FnOnce(bool) + Send>;
const WAITING: usize = 300;
/// The latest request goes first, so scrolling shows what the person is looking at right now.
pub struct Pool { queue: Mutex<Vec<Job>>, ready: Condvar }
impl Pool {
    pub fn start() -> Arc<Self> {
        let pool = Arc::new(Self { queue: Default::default(), ready: Condvar::new() });
        for _ in 0..threads().max(2) {
            let p = pool.clone();
            std::thread::spawn(move || {
                system::init_thread();
                loop {
                    let mut q = p.queue.lock().unwrap();
                    while q.is_empty() { q = p.ready.wait(q).unwrap() }
                    let job = q.pop().unwrap();
                    drop(q);
                    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| job(false))); // a broken photo must not take the thread down
                }
            });
        }
        pool
    }
    pub fn push(&self, job: impl FnOnce(bool) + Send + 'static) {
        let mut q = self.queue.lock().unwrap();
        q.push(Box::new(job));
        let old = (q.len() > WAITING).then(|| q.remove(0)); // the oldest is long off screen
        drop(q);
        if let Some(old) = old { old(true) }
        self.ready.notify_one();
    }
}

/// When idle, prepares thumbnails of the newest photos on half of the cores, so scrolling is full right away.
pub fn prepare(lib: Arc<Library>, dir: PathBuf) {
    std::thread::spawn(move || {
        let Ok(pool) = rayon::ThreadPoolBuilder::new().num_threads((threads() / 2).max(1)).start_handler(|_| system::init_thread()).build() else { return };
        system::init_thread();
        let (mut rev, mut tried) = (0, std::collections::HashSet::new());
        loop {
            std::thread::sleep(std::time::Duration::from_secs(2));
            if lib.rev() == rev || lib.progress().scanning { continue }
            rev = lib.rev();
            let mut ids = lib.files().without_thumb(3000).unwrap_or_default();
            ids.retain(|id| tried.insert(*id)); // do not keep retrying what cannot be converted
            pool.install(|| ids.par_iter().for_each(|id| { let _ = std::panic::catch_unwind(|| serve(&lib, &dir, &format!("/thumb/{id}"))); }));
        }
    });
}

pub struct Answer { pub status: u16, pub mime: &'static str, pub body: Vec<u8> }
fn none() -> Answer { Answer { status: 404, mime: "text/plain", body: vec![] } }
fn jpeg(body: Vec<u8>) -> Answer { Answer { status: 200, mime: "image/jpeg", body } }

/// Always answers, even if the decoder panics on a broken photo; the window would wait forever otherwise.
pub fn answer(lib: &Library, dir: &Path, path: &str, late: bool) -> Answer {
    if late { return Answer { status: 503, ..none() } }
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| serve(lib, dir, path))).unwrap_or_else(|_| none())
}
/// Serves “/thumb/12” and “/full/12”, or “/full/12/3” turned by three quarters. The window only knows photo ids and cannot reach other files.
/// How far to turn comes from the address, not from the database: with fast clicks an address must never get, and cache, another turn than its own.
pub fn serve(lib: &Library, dir: &Path, path: &str) -> Answer {
    let mut parts = path.trim_matches('/').split('/');
    let (Some(kind), Some(Ok(id))) = (parts.next(), parts.next().map(str::parse::<i64>)) else { return none() };
    let by = match parts.next().map(str::parse::<u8>) { None => 0, Some(Ok(n @ 0..=3)) => n, _ => return none() };
    let Some(f) = lib.files().file(id) else { return none() };
    let src = Path::new(&f.path);
    let a = straight(lib, dir, kind, id, &f, src);
    // Not every browser heeds the orientation written in WebP and PNG, so then even a straight one is turned here.
    let own = || matches!(a.mime, "image/webp" | "image/png") && meta::orientation(src) != 1;
    if a.status != 200 || by == 0 && !own() { a } else { turned(a, src, by) }
}
/// Without turning. Thumbnails are stored like this, so a turn costs nothing and does not touch the disk.
fn straight(lib: &Library, dir: &Path, kind: &str, id: i64, f: &FileRow, src: &Path) -> Answer {
    if kind == "full" {
        if lib.rules.web_displayable(&f.path) { return original(src) }
        return make(src, LARGE).map_or_else(none, jpeg);
    }
    let cached: PathBuf = dir.join(format!("{:02x}", id & 255)).join(format!("{id}.jpg"));
    if f.thumb_v == f.v && let Ok(b) = std::fs::read(&cached) { return jpeg(b) }
    if f.offline { return none() }
    let Some(body) = make(src, SIZE) else {
        return if lib.rules.web_displayable(&f.path) { original(src) } else { none() };
    };
    // Write through a temporary file: a shutdown halfway leaves no partial thumbnail.
    let tmp = cached.with_extension(format!("{:?}.tmp", std::thread::current().id()).replace(['(', ')'], ""));
    let _ = std::fs::create_dir_all(cached.parent().unwrap());
    if std::fs::write(&tmp, &body).and_then(|_| std::fs::rename(&tmp, &cached)).is_ok() { let _ = lib.db().set_thumb(id, &f.v); }
    jpeg(body)
}
fn turned(a: Answer, src: &Path, by: u8) -> Answer {
    if let Some(b) = turn::jpeg(&a.body, by) { return jpeg(b) }
    let done = match a.mime {
        "image/avif" => own_heif(src, threads()).and_then(|img| turn::encode(img, Orientation::from_exif(turn::orientation(1, by))?, None, false)),
        _ => turn::pixels(&a.body, meta::orientation(src), by),
    };
    if let Some((mime, body)) = done { return Answer { status: 200, mime, body } }
    // The browser may know a format we do not; the system may know it too. A photo lying on its side is still better than none.
    make(src, LARGE).and_then(|b| turn::jpeg(&b, by)).map_or(a, jpeg)
}
fn original(p: &Path) -> Answer {
    let mime = match p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase().as_str() {
        "png" => "image/png", "gif" => "image/gif", "webp" => "image/webp", "avif" => "image/avif", "bmp" => "image/bmp", _ => "image/jpeg",
    };
    std::fs::read(p).map_or_else(|_| none(), |body| Answer { status: 200, mime, body })
}
pub fn make(p: &Path, size: u32) -> Option<Vec<u8>> {
    if rules::has_video_ext(p) { return video::still(p, size) }
    let ext = p.extension()?.to_str()?.to_ascii_lowercase();
    match &*ext {
        "jpg" | "jpeg" | "jfif" => finish(File::open(p).ok().and_then(|f| fast_jpeg(BufReader::new(f), size)).or_else(|| decode(p))?, size, turn::of_jpeg(p).unwrap_or_else(|| meta::orientation(p))),
        "png" | "gif" | "webp" | "bmp" | "tif" | "tiff" => finish(decode(p)?, size, meta::orientation(p)),
        "heic" | "heif" | "avif" => {
            // Small thumbnail on one thread (many run at once), large photo on all. The decoder handles rotation itself.
            let own = || finish(own_heif(p, if size > SIZE { threads() } else { 1 })?, size, 1);
            if cfg!(target_os = "macos") { system::thumbnail(p, size).or_else(own) } else { own().or_else(|| system::thumbnail(p, size)) }
        }
        _ => {
            let b = std::fs::read(p).ok()?;
            let (jpg, side) = raw::preview(&b).unzip();
            let own = || {
                let jpg = jpg?;
                let turn = match meta::orientation(p) { 1 => meta::turn(exif::Reader::new().read_from_container(&mut Cursor::new(jpg)).ok()), t => t };
                finish(fast_jpeg(Cursor::new(jpg), size)?, size, turn)
            };
            if side.is_some_and(|s| s >= size.min(1000)) { own().or_else(|| system::thumbnail(p, size)) } else { system::thumbnail(p, size).or_else(own) }
        }
    }.or_else(|| system::thumbnail(p, size))
}
pub(crate) fn finish(img: DynamicImage, size: u32, turn: u8) -> Option<Vec<u8>> {
    let mut img = if img.width().max(img.height()) > size { img.resize(size, size, FilterType::Triangle) } else { img };
    img.apply_orientation(Orientation::from_exif(turn).unwrap_or(Orientation::NoTransforms));
    encode(img)
}
/// iPhone photos without a system codec. Colours are converted to sRGB right away.
pub fn own_heif(p: &Path, threads: usize) -> Option<DynamicImage> {
    let options = heifer::Options::new().with_max_threads(threads).with_max_pixels(250_000_000);
    let img = heifer::decode_srgb_rgba8(&std::fs::read(p).ok()?, &options).ok()?;
    image::RgbaImage::from_raw(img.width as u32, img.height as u32, img.data).map(Into::into)
}
fn encode(img: DynamicImage) -> Option<Vec<u8>> {
    let rgba = img.to_rgba8(); // transparent images on a white background
    let mut rgb = RgbImage::new(rgba.width(), rgba.height());
    for (d, s) in rgb.pixels_mut().zip(rgba.pixels()) {
        let a = u32::from(s[3]);
        for i in 0..3 { d[i] = ((u32::from(s[i]) * a + 255 * (255 - a)) / 255) as u8 }
    }
    let mut out = vec![];
    JpegEncoder::new_with_quality(&mut out, 82).encode_image(&rgb).ok()?;
    Some(out)
}
fn decode(p: &Path) -> Option<DynamicImage> {
    ImageReader::open(p).ok()?.with_guessed_format().ok()?.decode().ok()
}
/// JPEG is decoded already scaled down, which is much faster for large photos.
fn fast_jpeg(mut r: impl Read + Seek, size: u32) -> Option<DynamicImage> {
    let mut magic = [0; 2];
    r.read_exact(&mut magic).ok()?;
    if magic != [0xff, 0xd8] { return None }
    r.rewind().ok()?;
    let mut d = jpeg_decoder::Decoder::new(r);
    d.read_info().ok()?;
    d.scale(size as u16, size as u16).ok()?;
    let px = d.decode().ok()?;
    let i = d.info()?;
    let (w, h) = (i.width.into(), i.height.into());
    match i.pixel_format {
        jpeg_decoder::PixelFormat::RGB24 => RgbImage::from_raw(w, h, px).map(Into::into),
        jpeg_decoder::PixelFormat::L8 => image::GrayImage::from_raw(w, h, px).map(Into::into),
        _ => None,
    }
}

/// macOS reads HEIC directly and fast.
#[cfg(target_os = "macos")]
pub(crate) mod system {
    use core_foundation::{base::{CFRelease, CFType, TCFType}, boolean::CFBoolean, data::{CFData, CFDataRef}, dictionary::{CFDictionary, CFDictionaryRef}, number::CFNumber, string::{CFString, CFStringRef}, url::{CFURL, CFURLRef}};
    use std::ffi::c_void;
    #[link(name = "ImageIO", kind = "framework")]
    unsafe extern "C" {
        static kCGImageSourceCreateThumbnailFromImageAlways: CFStringRef;
        static kCGImageSourceCreateThumbnailWithTransform: CFStringRef;
        static kCGImageSourceThumbnailMaxPixelSize: CFStringRef;
        fn CGImageSourceCreateWithURL(url: CFURLRef, options: CFDictionaryRef) -> *const c_void;
        fn CGImageSourceCreateThumbnailAtIndex(src: *const c_void, i: usize, options: CFDictionaryRef) -> *const c_void;
        fn CGImageDestinationCreateWithData(data: *const c_void, kind: CFStringRef, n: usize, options: CFDictionaryRef) -> *const c_void;
        fn CGImageDestinationAddImage(dst: *const c_void, img: *const c_void, props: CFDictionaryRef);
        fn CGImageDestinationFinalize(dst: *const c_void) -> bool;
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" { fn CFDataCreateMutable(alloc: *const c_void, cap: isize) -> *const c_void; }
    pub fn init_thread() {}
    pub fn thumbnail(p: &std::path::Path, size: u32) -> Option<Vec<u8>> {
        let url = CFURL::from_path(p, false)?;
        unsafe {
            let src = CGImageSourceCreateWithURL(url.as_concrete_TypeRef(), std::ptr::null());
            if src.is_null() { return None }
            let key = |k| CFString::wrap_under_get_rule(k);
            let opts: CFDictionary<CFString, CFType> = CFDictionary::from_CFType_pairs(&[
                (key(kCGImageSourceCreateThumbnailFromImageAlways), CFBoolean::true_value().as_CFType()),
                (key(kCGImageSourceCreateThumbnailWithTransform), CFBoolean::true_value().as_CFType()),
                (key(kCGImageSourceThumbnailMaxPixelSize), CFNumber::from(size as i32).as_CFType()),
            ]);
            let img = CGImageSourceCreateThumbnailAtIndex(src, 0, opts.as_concrete_TypeRef());
            CFRelease(src);
            if img.is_null() { return None }
            let out = jpeg(img);
            CFRelease(img);
            out
        }
    }
    /// `img` must be a valid CGImage; it stays with the caller.
    pub unsafe fn jpeg(img: *const c_void) -> Option<Vec<u8>> {
        unsafe {
            let data = CFDataCreateMutable(std::ptr::null(), 0);
            let dst = CGImageDestinationCreateWithData(data, CFString::new("public.jpeg").as_concrete_TypeRef(), 1, std::ptr::null());
            let mut ok = false;
            if !dst.is_null() {
                CGImageDestinationAddImage(dst, img, std::ptr::null());
                ok = CGImageDestinationFinalize(dst);
                CFRelease(dst);
            }
            let data = CFData::wrap_under_create_rule(data as CFDataRef);
            ok.then(|| data.bytes().to_vec())
        }
    }
}
/// Windows fallback: what we cannot do ourselves, Explorer may.
#[cfg(windows)]
pub(crate) mod system {
    use image::{DynamicImage, RgbaImage};
    use windows::Win32::Foundation::SIZE;
    use windows::Win32::Graphics::Gdi::{BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, DeleteObject, GetDC, GetDIBits, GetObjectW, HBITMAP, ReleaseDC};
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
    use windows::Win32::UI::Shell::{IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_BIGGERSIZEOK, SIIGBF_THUMBNAILONLY};
    use windows::core::HSTRING;
    pub fn init_thread() { let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }; }
    pub fn thumbnail(p: &std::path::Path, size: u32) -> Option<Vec<u8>> {
        unsafe {
            let item: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(p.as_os_str()), None).ok()?;
            let bmp = item.GetImage(SIZE { cx: size as i32, cy: size as i32 }, SIIGBF_THUMBNAILONLY | SIIGBF_BIGGERSIZEOK).ok()?;
            let img = pixels(bmp);
            let _ = DeleteObject(bmp.into());
            let img = DynamicImage::from(img?);
            super::encode(if img.width().max(img.height()) > size { img.resize(size, size, super::FilterType::Triangle) } else { img })
        }
    }
    unsafe fn pixels(bmp: HBITMAP) -> Option<RgbaImage> {
        unsafe {
            let mut b = BITMAP::default();
            if GetObjectW(bmp.into(), size_of::<BITMAP>() as i32, Some(&mut b as *mut _ as *mut _)) == 0 { return None }
            let (w, h) = (b.bmWidth, b.bmHeight.abs());
            let mut info = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() }, ..Default::default() };
            let mut px = vec![0u8; (w * h * 4) as usize];
            let dc = GetDC(None);
            let lines = GetDIBits(dc, bmp, 0, h as u32, Some(px.as_mut_ptr() as *mut _), &mut info, DIB_RGB_COLORS);
            ReleaseDC(None, dc);
            if lines == 0 { return None }
            for p in px.chunks_exact_mut(4) { p.swap(0, 2); p[3] = 255 }
            RgbaImage::from_raw(w as u32, h as u32, px)
        }
    }
}
#[cfg(not(any(windows, target_os = "macos")))]
pub(crate) mod system {
    pub fn init_thread() {}
    pub fn thumbnail(_: &std::path::Path, _: u32) -> Option<Vec<u8>> { None }
}
