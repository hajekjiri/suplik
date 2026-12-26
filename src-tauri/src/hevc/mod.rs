//! Plays HEVC videos where the window cannot: Windows without the paid extension from the store.
//! Pictures are decoded here, turned upright, converted to ordinary colours and compressed again by the H.264 encoder
//! that is a part of Windows. The window gets them in small pieces with the original sound. Nothing is stored on disk
//! and work runs only a few seconds ahead of what is being watched.
mod demux;
mod mux;
mod picture;
#[cfg(windows)]
mod windows;

use crate::library::Library;
use demux::{Colour, Movie, Sample};
use mux::{CLOCK, Piece};
use picture::{Converter, Picture};
use rust_h265::{DecodeError, DecodeLimits, Decoder, NalUnitType, parse_hvcc, parse_nal};
use serde_json::{Value, json};
use std::cmp::Reverse;
use std::collections::{BinaryHeap, VecDeque};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, SyncSender, TryRecvError, TrySendError, sync_channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// A compressed picture, an H.264 stream with start codes. Pictures come out in the order they went in.
pub struct Packet { pub time: i64, pub key: bool, pub data: Vec<u8> }
/// Compresses NV12 pictures in BT.709. Times are in 1/90000 s; there must be a key picture at least every two seconds.
pub trait Encoder {
    fn encode(&mut self, nv12: &[u8], time: i64) -> Result<Vec<Packet>, String>;
    fn finish(&mut self) -> Result<Vec<Packet>, String>;
}
#[derive(Clone, Copy, Debug)]
pub struct Shape { pub w: u32, pub h: u32, pub fps: f64 }
pub type MakeEncoder = fn(Shape) -> Result<Box<dyn Encoder>, String>;
/// Only Windows has an encoder here; elsewhere the system either plays HEVC itself or the button remains.
/// If it is missing (Windows N), it turns out with the first picture and the button remains as well.
pub fn system_encoder() -> Option<MakeEncoder> {
    #[cfg(windows)]
    return Some(windows::encoder);
    #[cfg(not(windows))]
    None
}

/// 4K and a bit more. Memory for one picture grows with it and slower computers would not keep up anyway.
const LIMITS: DecodeLimits = DecodeLimits { max_picture_pixels: 4096 * 2304, max_picture_memory_bytes: 128 << 20 };
/// With no one asking for so long, for example during a pause, the memory is given back. The window then opens the place again.
const IDLE: Duration = Duration::from_secs(30);
/// More pictures a second than this cost too much and most screens do not show them.
const FAST: f64 = 70.0;
/// In one piece. Only a file made to do harm has more; the size of one sample is limited too, so this cannot overflow.
const MAX_SOUND: u32 = 64 << 20;

// ---------- sessions ----------
/// One video plays at a time, so opening the next one ends the previous one.
pub struct Sessions { make: Option<MakeEncoder>, last: AtomicU64, now: Mutex<Option<Arc<Session>>> }
struct Session { id: u64, chunks: Mutex<Receiver<Chunk>>, state: Arc<State> }
/// An empty piece is the end.
type Chunk = Result<Vec<u8>, String>;
struct State { stop: AtomicBool, thin: AtomicBool, asked: Mutex<Option<Instant>> }
// `thin`: half of the pictures is enough. `asked`: when the window got the last piece, nothing while it waits for one.
impl State {
    fn alive(&self) -> bool {
        if self.asked.lock().unwrap().is_some_and(|t| t.elapsed() > IDLE) { self.stop.store(true, Relaxed) }
        !self.stop.load(Relaxed)
    }
}
impl Drop for Session { fn drop(&mut self) { self.state.stop.store(true, Relaxed) } }

impl Sessions {
    pub fn new(make: Option<MakeEncoder>) -> Self { Self { make, last: AtomicU64::new(0), now: Mutex::default() } }
    /// For the window: only videos the library knows, by id.
    pub fn open_id(&self, lib: &Library, args: &Value) -> Result<Value, String> {
        let f = args["id"].as_i64().and_then(|id| lib.files().file(id)).filter(|f| lib.rules.is_video(&f.path)).ok_or("The video is gone.")?;
        self.open(Path::new(&f.path), args["from"].as_f64().unwrap_or(0.0))
    }
    /// Starts converting from the given second. Only HEVC gets this far, anything else is an error right away.
    pub fn open(&self, path: &Path, from: f64) -> Result<Value, String> {
        let make = self.make.ok_or("no encoder in this system")?;
        let movie = demux::read(&mut File::open(path).map_err(text)?)?;
        let from = if from.is_finite() { from.clamp(0.0, movie.seconds) } else { 0.0 };
        let id = self.last.fetch_add(1, Relaxed) + 1;
        let answer = json!({ "session": id, "seconds": movie.seconds, "mime": mux::mime(movie.audio.is_some()) });
        let state = Arc::new(State { stop: false.into(), thin: false.into(), asked: Mutex::new(Some(Instant::now())) });
        let (chunks, rx) = sync_channel(2);
        let old = self.now.lock().unwrap().replace(Arc::new(Session { id, chunks: Mutex::new(rx), state: state.clone() }));
        if let Some(old) = old { old.state.stop.store(true, Relaxed) }
        start(path.to_path_buf(), movie, from, make, chunks, state);
        Ok(answer)
    }
    /// Waits for the next piece; an empty one is the end. “gone” means it was closed or idle and can be opened again.
    pub fn next(&self, id: u64) -> Chunk {
        let s = self.now.lock().unwrap().clone().filter(|s| s.id == id).ok_or("gone")?;
        *s.state.asked.lock().unwrap() = None;
        let chunk = s.chunks.lock().unwrap().recv();
        *s.state.asked.lock().unwrap() = Some(Instant::now());
        // Without a last word: either stopped on purpose, or the decoder fell over a broken file.
        chunk.unwrap_or_else(|_| Err(if s.state.stop.load(Relaxed) { "gone" } else { "the conversion broke down" }.into()))
    }
    pub fn close(&self, id: u64) { let _old = self.now.lock().unwrap().take_if(|s| s.id == id); }
}
fn text(e: impl ToString) -> String { e.to_string() }

/// Waits for room, but not when no one wants the result anymore.
fn offer<T>(to: &SyncSender<T>, mut item: T, state: &State) -> bool {
    loop {
        match to.try_send(item) {
            Ok(()) => return true,
            Err(TrySendError::Disconnected(_)) => return false,
            Err(TrySendError::Full(back)) => { if !state.alive() { return false } item = back; std::thread::sleep(Duration::from_millis(4)) }
        }
    }
}

// ---------- conversion ----------
/// One thread decodes and converts colours, the other compresses and packs, so that they do not wait for each other.
fn start(path: PathBuf, movie: Movie, from: f64, make: MakeEncoder, chunks: SyncSender<Chunk>, state: Arc<State>) {
    let (pictures, rx) = sync_channel::<Result<(Picture, i64), String>>(4);
    let movie = Arc::new(movie);
    let fps = rate(&movie);
    let (m, s, p) = (movie.clone(), state.clone(), path.clone());
    std::thread::spawn(move || {
        // A decoder that falls over must not look like the end of the video.
        let work = std::panic::AssertUnwindSafe(|| decode(&p, &m, from, fps, &s, |pic, time| offer(&pictures, Ok((pic, time)), &s)));
        let done = std::panic::catch_unwind(work).unwrap_or_else(|_| Err("the decoder broke down".into()));
        if let Err(e) = done { offer(&pictures, Err(e), &s); }
    });
    std::thread::spawn(move || {
        let last = match pack(&path, &movie, from, fps, make, &rx, &chunks, &state) { Ok(true) => Ok(vec![]), Ok(false) => return, Err(e) => { eprintln!("HEVC: {e}"); Err(e) } };
        offer(&chunks, last, &state);
    });
}
fn rate(m: &Movie) -> f64 {
    let (s, (a, b)) = (&m.video.track.samples, m.video.track.span());
    if s.len() < 2 || b <= a { 30.0 } else { ((s.len() - 1) as f64 * f64::from(m.video.track.scale) / (b - a) as f64).clamp(1.0, 1000.0) }
}
fn clock(time: i64, scale: u32) -> i64 { (i128::from(time) * i128::from(CLOCK) / i128::from(scale)) as i64 }
fn load(f: &mut File, s: &Sample) -> std::io::Result<Vec<u8>> {
    let mut b = vec![0; s.size as usize];
    f.seek(SeekFrom::Start(s.at))?;
    f.read_exact(&mut b)?;
    Ok(b)
}
/// The last key picture shown at `time` or earlier.
fn key_before(samples: &[Sample], time: i64) -> usize {
    samples.iter().enumerate().filter(|(_, s)| s.sync && s.time <= time).max_by_key(|(_, s)| s.time).map_or(0, |(i, _)| i)
}

fn decoder(movie: &Movie, threads: usize) -> Result<Decoder, String> {
    let mut d = Decoder::with_limits(LIMITS).with_display_order().with_threads(threads);
    for n in movie.video.sets.iter().filter_map(|s| parse_nal(s)) { if let Err(e) = d.decode_nal(&n) { fatal(e)? } }
    Ok(d)
}
/// Damage is survived, a format we do not know is not.
fn fatal(e: DecodeError) -> Result<(), String> { if matches!(e, DecodeError::Unsupported(_) | DecodeError::ResourceLimit(_)) { Err(text(e)) } else { Ok(()) } }
fn converter(movie: &Movie, frame: &rust_h265::Frame) -> Converter {
    let vui = movie.video.sets.iter().filter_map(|s| parse_nal(s)).filter(|n| n.nal_unit_type == NalUnitType::Sps).find_map(|n| heifer_hevc_dec::params::Sps::parse(&n.rbsp).ok()?.vui);
    let own = vui.map(|v| Colour { primaries: v.colour_primaries, transfer: v.transfer_characteristics, matrix: v.matrix_coeffs, full: v.video_full_range_flag });
    let mut c = own.filter(|c| c.matrix != 2).or(movie.video.colour).or(own).unwrap_or(Colour { primaries: 2, transfer: 2, matrix: 2, full: false });
    if c.matrix == 2 { c.matrix = if frame.width.min(frame.height) >= 720 { 1 } else { 6 } }
    Converter::new(c, frame.bit_depth, movie.video.quarter_turns)
}

/// Decodes from the key picture before `from` and gives away upright pictures from `from` on, until `give` says no.
fn decode(path: &Path, movie: &Movie, from: f64, fps: f64, state: &State, mut give: impl FnMut(Picture, i64) -> bool) -> Result<(), String> {
    let mut f = File::open(path).map_err(text)?;
    let (track, length) = (&movie.video.track, movie.video.length_size as u8);
    let time = |s: &Sample| clock(s.time, track.scale);
    // At the very end, or where only the sound goes on, the last picture remains.
    let from = ((from * f64::from(CLOCK)) as i64).min(clock(track.span().1, track.scale));
    let first = key_before(&track.samples, (from as f64 / f64::from(CLOCK) * f64::from(track.scale)) as i64);
    // One core is left for the window and the sound. More than six threads bring little and each needs memory for a picture.
    let threads = std::thread::available_parallelism().map_or(2, |n| n.get()).saturating_sub(1).clamp(1, 6);
    let mut d = decoder(movie, threads)?;
    let mut convert: Option<Converter> = None;
    let (mut times, mut last) = (BinaryHeap::new(), i64::MIN);
    let step = (f64::from(CLOCK) / fps) as i64;
    let (mut fresh, mut damaged, mut errors, mut shown, mut layer) = (true, false, 0, 0u64, 0);
    let (mut fed, mut dropped) = (0u64, 0u64);
    let mut show = |frame: rust_h265::Frame, times: &mut BinaryHeap<Reverse<i64>>| -> Result<bool, String> {
        let Some(Reverse(t)) = times.pop() else { return Ok(true) };
        shown += 1;
        if t + step <= from || t <= last || state.thin.load(Relaxed) && t < last.saturating_add(i64::from(CLOCK) / 34) { return Ok(true) }
        last = t;
        let pic = convert.get_or_insert_with(|| converter(movie, &frame)).convert(&frame).ok_or("unsupported format of pictures")?;
        Ok(give(pic, t.max(0)))
    };
    for s in &track.samples[first..] {
        if !state.alive() { return Ok(()) }
        if s.sync && damaged {
            // Some pictures may never come out; a clean start keeps the sound and the picture together.
            while let Some(frame) = d.flush() { if !show(frame, &mut times)? { return Ok(()) } }
            times.clear();
            d = decoder(movie, threads)?;
            (fresh, damaged) = (true, false);
        }
        let data = match load(&mut f, s) { Ok(d) => d, Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => break, Err(e) => return Err(text(e)) };
        let nals = parse_hvcc(&data, length);
        let Some(kind) = nals.iter().find(|n| n.nal_unit_type.is_vcl() && n.nuh_layer_id == 0) else { damaged = true; continue };
        // Pictures that need something from before the place where decoding began.
        if fresh && matches!(kind.nal_unit_type, NalUnitType::RaslN | NalUnitType::RaslR) { continue }
        if !kind.nal_unit_type.is_irap() && !matches!(kind.nal_unit_type, NalUnitType::RadlN | NalUnitType::RadlR) { fresh = false }
        layer = layer.max(kind.temporal_id);
        // Nothing depends on these, so when there is no time they need not even be decoded.
        if state.thin.load(Relaxed) && kind.temporal_id == layer && matches!(kind.nal_unit_type, NalUnitType::TrailN | NalUnitType::TsaN | NalUnitType::StsaN) && dropped < fed { dropped += 1; continue }
        fed += 1;
        times.push(Reverse(time(s)));
        for n in &nals { if let Err(e) = d.decode_nal(n) { fatal(e)?; damaged = true; errors += 1 } }
        while let Some(frame) = d.next_output() { if !show(frame, &mut times)? { return Ok(()) } }
        if times.len() > 64 { times.pop(); damaged = true }
    }
    while let Some(frame) = d.flush() { if !show(frame, &mut times)? { return Ok(()) } }
    if shown == 0 { return Err(format!("nothing could be decoded ({errors} errors)")) }
    Ok(())
}

/// Compresses pictures and sends them with the sound. `false` means no one is listening anymore.
#[allow(clippy::too_many_arguments)]
fn pack(path: &Path, movie: &Movie, from: f64, fps: f64, make: MakeEncoder, pictures: &Receiver<Result<(Picture, i64), String>>, chunks: &SyncSender<Chunk>, state: &State) -> Result<bool, String> {
    let mut f = File::open(path).map_err(text)?;
    if fps > FAST { state.thin.store(true, Relaxed) }
    let fps = if fps > FAST { 34.0f64.min(fps) } else { fps };
    let step = (f64::from(CLOCK) / fps) as u32;
    let mut sound: VecDeque<Sample> = movie.audio.iter().flat_map(|a| a.track.samples.iter().filter(|s| s.time >= 0 && s.time as f64 / f64::from(a.track.scale) >= from - 0.03)).copied().collect();
    let audio_scale = movie.audio.as_ref().map_or(1, |a| a.track.scale);
    let (mut encoder, mut size) = (None::<Box<dyn Encoder>>, (0, 0));
    let (mut ready, mut number) = (Vec::<Piece>::new(), 0);
    let (began, mut waited, mut start) = (Instant::now(), Duration::ZERO, None);
    loop {
        let next = loop {
            match pictures.try_recv() {
                Ok(p) => break Some(p?),
                Err(TryRecvError::Disconnected) => break None,
                Err(TryRecvError::Empty) => { if !state.alive() { return Ok(false) } std::thread::sleep(Duration::from_millis(1)) }
            }
        };
        let end = next.is_none();
        let packets = match &next {
            Some((p, time)) => {
                if encoder.is_none() { encoder = Some(make(Shape { w: p.w as u32, h: p.h as u32, fps })?); size = (p.w, p.h) }
                if size != (p.w, p.h) { return Err("the size of pictures changes".into()) }
                encoder.as_mut().unwrap().encode(&p.data, *time)?
            }
            None => match &mut encoder { Some(e) => e.finish()?, None => return if state.alive() { Err("nothing could be decoded".into()) } else { Ok(false) } },
        };
        for p in packets {
            if number == 0 && ready.is_empty() {
                if !p.key { return Err("the encoder did not start with a key picture".into()) }
                start = Some(p.time);
                let head = mux::header(size.0 as u16, size.1 as u16, &p.data, movie.audio.as_ref()).ok_or("the encoder gave no header")?;
                if !offer(chunks, Ok(head), state) { return Ok(false) }
            }
            if let Some(l) = ready.last_mut() { l.length = (p.time - l.time).clamp(1, i64::from(CLOCK) * 60) as u32 }
            ready.push(Piece { time: p.time, length: step, key: p.key, data: mux::with_lengths(&p.data) });
        }
        // The length of the last picture is known only from the next one, so it waits.
        let full = ready.len() > 1 && ready[ready.len() - 1].time - ready[0].time >= i64::from(CLOCK) * if number == 0 { 25 } else { 50 } / 100;
        if !full && !end { continue }
        if start.is_none() { return Err("the encoder gave nothing".into()) }
        let rest = if end { vec![] } else { vec![ready.pop().unwrap()] };
        let until = rest.first().map_or(i64::MAX, |p| p.time);
        let (mut heard, mut loud) = (vec![], 0);
        while let Some(s) = sound.pop_front_if(|s| clock(s.time, audio_scale) < until) {
            let length = sound.front().map_or(1024, |n| (n.time - s.time).clamp(1, 1 << 20) as u32);
            loud += s.size;
            if loud > MAX_SOUND { return Err("too much sound for one picture".into()) }
            match load(&mut f, &s) { Ok(data) => heard.push(Piece { time: s.time, length, key: true, data }), Err(_) => { sound.clear(); break } }
        }
        if !ready.is_empty() || !heard.is_empty() {
            number += 1;
            let offered = Instant::now();
            if !offer(chunks, Ok(mux::fragment(number, &ready, &heard)), state) { return Ok(false) }
            waited += offered.elapsed();
        }
        if end { return Ok(true) }
        ready = rest;
        // Fast videos (60 pictures a second) go down to half when this computer is slow.
        let done = (until - start.unwrap_or(until)) as f64 / f64::from(CLOCK);
        if fps > 40.0 && done > 1.0 && (began.elapsed() - waited).as_secs_f64() > done * 0.8 { state.thin.store(true, Relaxed) }
    }
}

// ---------- check ----------
/// Converts the whole video and describes in words how it went: “--check-video” for a computer where something does not play.
pub fn check(path: &Path, make: Option<MakeEncoder>) -> String {
    let mut out = vec![format!("Šuplík {}, jader procesoru: {}", env!("CARGO_PKG_VERSION"), std::thread::available_parallelism().map_or(0, |n| n.get())), format!("Video: {}", path.display())];
    let (sessions, began) = (Sessions::new(make), Instant::now());
    let mut first = None;
    let done = sessions.open(path, 0.0).and_then(|v| loop {
        let piece = sessions.next(v["session"].as_u64().unwrap_or(0))?;
        if piece.is_empty() { break Ok(v["seconds"].as_f64().unwrap_or(0.0)) }
        first.get_or_insert_with(|| began.elapsed());
    });
    match done {
        Ok(seconds) => {
            let took = began.elapsed().as_secs_f64().max(0.001);
            out.push("Převod: v pořádku, softwarový kodér H.264 z Windows (Media Foundation)".into());
            out.push(format!("Rychlost: {:.1}x oproti přehrávání ({seconds:.1} s videa za {took:.1} s), první obraz za {:.0} ms", seconds / took, first.unwrap_or_default().as_secs_f64() * 1000.0));
        }
        Err(e) => out.push(format!("Převod: nepovedl se ({e})")),
    }
    out.push(match std::panic::catch_unwind(|| still(path)).ok().flatten() { Some(i) => format!("Náhled: v pořádku, {}x{}", i.width(), i.height()), None => "Náhled: nepovedl se".into() });
    out.join("\r\n") + "\r\n"
}

// ---------- still ----------
/// A picture from the first second for the grid, from a single key picture, so it is cheap.
pub fn still(path: &Path) -> Option<image::RgbImage> {
    let mut f = File::open(path).ok()?;
    let movie = demux::read(&mut f).ok()?;
    let track = &movie.video.track;
    let data = load(&mut f, track.samples.get(key_before(&track.samples, track.scale.into()))?).ok()?;
    let mut d = decoder(&movie, 1).ok()?;
    for n in parse_hvcc(&data, movie.video.length_size as u8) { d.decode_nal(&n).ok()?; }
    let frame = d.flush()?;
    picture::to_image(&converter(&movie, &frame).convert(&frame)?)
}
