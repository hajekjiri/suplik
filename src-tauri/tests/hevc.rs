//! Conversion of HEVC videos. tests/data/hevc.mov is made up: four colours in HLG, 10 bits, turned by 90°, with pictures out of order and AAC sound.
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use suplik::hevc::{Encoder, Packet, Sessions, Shape};

fn sample() -> PathBuf { Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/hevc.mov") }
fn copy(bytes: &[u8]) -> tempfile::NamedTempFile { let mut f = tempfile::NamedTempFile::new().unwrap(); f.write_all(bytes).unwrap(); f }

/// Compresses nothing: every picture becomes a few bytes, the first ones with something like parameter sets.
struct Fake(Shape);
type Seen = (u32, u32, i64, Vec<u8>); // width, height, time, points
static SEEN: Mutex<Vec<Seen>> = Mutex::new(vec![]);
fn fake(s: Shape) -> Result<Box<dyn Encoder>, String> { Ok(Box::new(Fake(s))) }
impl Encoder for Fake {
    fn encode(&mut self, nv12: &[u8], time: i64) -> Result<Vec<Packet>, String> {
        let (w, h) = (self.0.w as usize, self.0.h as usize);
        assert_eq!(nv12.len(), w * h * 3 / 2);
        // One point from the middle of every quarter.
        let points = [(1, 1), (3, 1), (1, 3), (3, 3)].iter().flat_map(|(x, y)| { let (x, y) = (w * x / 4, h * y / 4); let c = w * h + y / 2 * w + (x & !1); [nv12[y * w + x], nv12[c], nv12[c + 1]] }).collect();
        SEEN.lock().unwrap().push((self.0.w, self.0.h, time, points));
        Ok(vec![Packet { time, key: true, data: [&[0, 0, 0, 1, 0x67, 100, 0, 31, 1][..], &[0, 0, 0, 1, 0x68, 1, 2], &[0, 0, 1, 0x65, 9, 9]].concat() }])
    }
    fn finish(&mut self) -> Result<Vec<Packet>, String> { Ok(vec![]) }
}
fn all(s: &Sessions, path: &Path, from: f64) -> Result<Vec<Vec<u8>>, String> {
    let id = s.open(path, from)?["session"].as_u64().unwrap();
    let mut out = vec![];
    loop { let c = s.next(id)?; if c.is_empty() { return Ok(out) } out.push(c) }
}
/// Bodies of all boxes on this path.
fn dig<'a>(b: &'a [u8], path: &[&[u8; 4]]) -> Vec<&'a [u8]> {
    let (mut out, mut at) = (vec![], 0);
    while at < b.len() {
        let size = u32::from_be_bytes(b[at..at + 4].try_into().unwrap()) as usize;
        if &b[at + 4..at + 8] == path[0] { let body = &b[at + 8..at + size]; if path.len() == 1 { out.push(body) } else { out.extend(dig(body, &path[1..])) } }
        at += size;
    }
    assert_eq!(at, b.len());
    out
}
fn number(b: &[u8], at: usize) -> u32 { u32::from_be_bytes(b[at..at + 4].try_into().unwrap()) }

/// The tests share `SEEN`, so everything that looks into it is one test.
#[test]
fn pictures_come_upright_in_order_and_in_ordinary_colours() {
    let sessions = Sessions::new(Some(fake));
    let chunks = all(&sessions, &sample(), 0.0).unwrap();
    let seen = std::mem::take(&mut *SEEN.lock().unwrap());
    assert_eq!(seen.len(), 180);
    for (i, (w, h, time, points)) in seen.iter().enumerate() {
        assert_eq!((*w, *h, *time), (352, 640, i as i64 * 3000));
        // Green, grey, red and blue as they were before HDR, in BT.709.
        for (got, want) in points.iter().zip([117u8, 101, 80, 179, 128, 128, 78, 114, 197, 79, 186, 116]) { assert!(got.abs_diff(want) <= 8, "{points:?}") }
    }
    // The header, then pieces that follow each other without a gap, both the picture and the sound.
    assert_eq!(dig(&chunks[0], &[b"moov", b"trak"]).len(), 2);
    let (mut video, mut sound) = (0u64, 0u64);
    for c in &chunks[1..] {
        for t in dig(c, &[b"moof", b"traf"]) {
            let (id, time, trun) = (number(dig(t, &[b"tfhd"])[0], 4), dig(t, &[b"tfdt"])[0], dig(t, &[b"trun"])[0]);
            let next = if id == 1 { &mut video } else { &mut sound };
            assert!(u64::from_be_bytes(time[4..12].try_into().unwrap()).abs_diff(*next) <= 1);
            *next += (0..number(trun, 4) as usize).map(|i| u64::from(number(trun, 12 + i * 12))).sum::<u64>();
        }
        let sizes: u32 = dig(c, &[b"moof", b"traf", b"trun"]).iter().flat_map(|t| (0..number(t, 4) as usize).map(|i| number(t, 16 + i * 12))).sum();
        assert_eq!(dig(c, &[b"mdat"])[0].len(), sizes as usize);
    }
    assert_eq!(video, 180 * 3000);
    assert!((sound as f64 / 44_100.0 - 6.0).abs() < 0.1, "{sound}");

    // From the middle: the first picture is the one shown at that moment, although decoding starts sooner.
    all(&sessions, &sample(), 3.51).unwrap();
    let seen = std::mem::take(&mut *SEEN.lock().unwrap());
    assert_eq!((seen[0].2, seen.len()), (105 * 3000, 75));
    // Past the end is not an error that would hide the player.
    assert!(all(&sessions, &sample(), 1e9).is_ok());

    // Damaged pictures: whatever comes, it ends and does not panic.
    let good = std::fs::read(sample()).unwrap();
    let mut seed = 7u32;
    let mut random = |n: usize| { seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223); (seed >> 8) as usize % n };
    for _ in 0..5 {
        let mut b = good.clone();
        for _ in 0..12 { let i = 40 + random(b.len() - 40); b[i] ^= 1 << random(8) }
        let _ = all(&sessions, copy(&b).path(), 0.0);
        let _ = suplik::hevc::still(copy(&b).path());
    }
    for cut in [0, 7, 1000, good.len() / 2, good.len() - 1] { assert!(all(&sessions, copy(&good[..cut]).path(), 0.0).is_err()) }
}

#[test]
fn only_one_video_at_a_time_and_nothing_stays_behind() {
    fn slow(s: Shape) -> Result<Box<dyn Encoder>, String> { COUNT.fetch_add(1, std::sync::atomic::Ordering::SeqCst); Ok(Box::new(Slow(Fake(s)))) }
    static COUNT: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);
    struct Slow(Fake);
    impl Encoder for Slow {
        fn encode(&mut self, _: &[u8], time: i64) -> Result<Vec<Packet>, String> { std::thread::sleep(Duration::from_millis(5)); Ok(vec![Packet { time, key: true, data: vec![0, 0, 1, 0x67, 77, 0, 31, 0, 0, 1, 0x68, 1, 0, 0, 1, 0x65, 1] }]) }
        fn finish(&mut self) -> Result<Vec<Packet>, String> { self.0.finish() }
    }
    impl Drop for Slow { fn drop(&mut self) { COUNT.fetch_sub(1, std::sync::atomic::Ordering::SeqCst); } }
    let s = Sessions::new(Some(slow));
    let id = |v: serde_json::Value| v["session"].as_u64().unwrap();
    let first = id(s.open(&sample(), 0.0).unwrap());
    assert!(!s.next(first).unwrap().is_empty());
    let second = id(s.open(&sample(), 1.0).unwrap());
    assert_eq!(s.next(first).unwrap_err(), "gone");
    assert!(!s.next(second).unwrap().is_empty());
    s.close(first); // late news about the old one must not close the new one
    assert!(!s.next(second).unwrap().is_empty());
    s.close(second);
    assert_eq!(s.next(second).unwrap_err(), "gone");
    let end = Instant::now() + Duration::from_secs(10);
    while COUNT.load(std::sync::atomic::Ordering::SeqCst) > 0 { assert!(Instant::now() < end, "still converting"); std::thread::sleep(Duration::from_millis(10)) }
}

#[test]
fn other_files_are_left_to_the_player() {
    let s = Sessions::new(Some(fake));
    assert!(s.open(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/sample.heic"), 0.0).is_err());
    assert!(s.open(Path::new("/nowhere.mov"), 0.0).is_err());
    let mut avc = std::fs::read(sample()).unwrap();
    let i = avc.windows(4).position(|w| w == b"hvc1").unwrap();
    avc[i..i + 4].copy_from_slice(b"avc1");
    assert_eq!(s.open(copy(&avc).path(), 0.0).unwrap_err(), "not HEVC");
    assert!(Sessions::new(None).open(&sample(), 0.0).is_err());
}

#[test]
fn check_for_people() {
    let s = suplik::hevc::check(&sample(), Some(quiet));
    assert!(s.contains("Převod: v pořádku") && s.contains("Náhled: v pořádku, 352x640"), "{s}");
    let s = suplik::hevc::check(Path::new("/nowhere.mov"), Some(quiet));
    assert!(s.contains("Převod: nepovedl se"), "{s}");
}
/// Unlike `fake` it leaves no traces in `SEEN`.
fn quiet(_: Shape) -> Result<Box<dyn Encoder>, String> {
    struct Quiet;
    impl Encoder for Quiet {
        fn encode(&mut self, _: &[u8], time: i64) -> Result<Vec<Packet>, String> { Ok(vec![Packet { time, key: true, data: vec![0, 0, 1, 0x67, 77, 0, 31, 0, 0, 1, 0x68, 1, 0, 0, 1, 0x65, 1] }]) }
        fn finish(&mut self) -> Result<Vec<Packet>, String> { Ok(vec![]) }
    }
    Ok(Box::new(Quiet))
}
/// Whatever happens to the encoder, the window gets an error and shows the button, and the next video works again.
#[test]
fn broken_encoders_are_only_an_error() {
    struct Broken(u8, u32);
    impl Encoder for Broken {
        fn encode(&mut self, _: &[u8], time: i64) -> Result<Vec<Packet>, String> {
            self.1 += 1;
            match self.0 {
                0 => Err("no".into()),
                1 => panic!("a test of a panic"),
                2 => Ok(vec![Packet { time, key: true, data: vec![1, 2, 3] }]), // not H.264
                3 if self.1 > 40 => Err("in the middle".into()),
                3 => Ok(vec![Packet { time, key: true, data: vec![0, 0, 1, 0x67, 77, 0, 31, 0, 0, 1, 0x68, 1, 0, 0, 1, 0x65, 1] }]),
                _ => Ok(vec![]), // takes everything, gives nothing
            }
        }
        fn finish(&mut self) -> Result<Vec<Packet>, String> { Ok(vec![]) }
    }
    let kinds: [suplik::hevc::MakeEncoder; 6] = [|_| Err("missing".into()), |_| Ok(Box::new(Broken(0, 0))), |_| Ok(Box::new(Broken(1, 0))), |_| Ok(Box::new(Broken(2, 0))), |_| Ok(Box::new(Broken(3, 0))), |_| Ok(Box::new(Broken(4, 0)))];
    for (i, make) in kinds.into_iter().enumerate() {
        let s = Sessions::new(Some(make));
        for _ in 0..2 { assert!(all(&s, &sample(), 0.0).is_err(), "{i}") }
    }
}

#[test]
fn still_is_upright() {
    let i = suplik::hevc::still(&sample()).unwrap();
    assert_eq!(i.dimensions(), (352, 640));
    for ((x, y), want) in [((80, 100), [40u8, 160, 60]), ((270, 100), [190; 3]), ((80, 500), [200, 40, 40]), ((270, 500), [50, 70, 200])] {
        assert!(i.get_pixel(x, y).0.iter().zip(want).all(|(a, b)| a.abs_diff(b) < 20), "{:?} instead of {want:?}", i.get_pixel(x, y));
    }
}

/// The encoder of Windows itself, where it is: servers and Windows N come without it and must get a plain error.
#[test]
fn windows_encoder() {
    let Some(make) = suplik::hevc::system_encoder() else { return };
    if let Err(e) = make(Shape { w: 640, h: 480, fps: 30.0 }) { return eprintln!("skipped: {e}") }
    let chunks = all(&Sessions::new(Some(make)), &sample(), 0.0).unwrap();
    assert_eq!(dig(&chunks[0], &[b"moov", b"trak"]).len(), 2);
    let pictures: u32 = chunks[1..].iter().flat_map(|c| dig(c, &[b"moof", b"traf"])).filter(|t| number(dig(t, &[b"tfhd"])[0], 4) == 1).map(|t| number(dig(t, &[b"trun"])[0], 4)).sum();
    assert_eq!(pictures, 180);
}
