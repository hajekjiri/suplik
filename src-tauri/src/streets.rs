//! Streets for the close-up map: vector tiles downloaded from OpenFreeMap while somebody looks at them, and kept on disk.
//!
//! The window asks only for tile numbers. The address is fixed here and nothing about the user goes with the request.
//! Conditions of the source: https://openfreemap.org/tos/ (no key, no limits on views, at most 4 parallel requests).
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub const SOURCE: &str = "https://tiles.openfreemap.org";
/// The source has nothing deeper; the window draws closer views from these tiles.
pub const MAX_ZOOM: u8 = 14;
const PARALLEL: usize = 4;
const CAP: u64 = 200 << 20;
const MAX_PACKED: u64 = 4 << 20;
const MAX_TILE: u64 = 24 << 20;
/// How long the streets of an older map edition are good enough, in days.
const GOOD_FOR: u64 = 90;

/// Pages of the authors of the map, which the note on the map leads to.
pub fn credit(id: Option<i64>) -> &'static str { if id == Some(1) { "https://openmaptiles.org/" } else { "https://www.openstreetmap.org/copyright" } }

pub type Tile = (u8, u32, u32);
pub fn valid((z, x, y): Tile) -> bool { z <= MAX_ZOOM && x < 1 << z && y < 1 << z }

/// The source publishes a new edition every week under a new address. `day` is when we first saw it and names its folder.
#[derive(Serialize, Deserialize, Clone, Default)]
struct Edition { tiles: String, checked: u64, day: u64 }
#[derive(Default)]
struct State { wanted: HashSet<Tile>, running: usize, edition: Option<Edition>, rest: Option<Instant>, failures: u32, used: Option<u64> }
pub struct Streets { dir: PathBuf, source: String, cap: u64, agent: ureq::Agent, state: Mutex<State>, turn: Condvar, asking: Mutex<()> }

fn now() -> u64 { SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs()) }
/// Unpacks a tile; damaged data fail its checksum.
fn unpack(b: &[u8]) -> Option<Vec<u8>> {
    if !b.starts_with(&[0x1f, 0x8b]) { return Some(b.into()) }
    let mut out = vec![];
    flate2::read::GzDecoder::new(b).take(MAX_TILE + 1).read_to_end(&mut out).ok()?;
    (out.len() as u64 <= MAX_TILE).then_some(out)
}
fn save(file: &Path, b: &[u8]) -> std::io::Result<()> {
    std::fs::create_dir_all(file.parent().unwrap())?;
    let tmp = file.with_extension(format!("{:?}.tmp", std::thread::current().id()).replace(['(', ')'], ""));
    std::fs::write(&tmp, b)?;
    std::fs::rename(tmp, file)
}

impl Streets {
    pub fn new(dir: PathBuf) -> Self { Self::with(dir, SOURCE, CAP) }
    pub fn with(dir: PathBuf, source: &str, cap: u64) -> Self {
        let agent = ureq::Agent::config_builder()
            .https_only(source.starts_with("https:")).max_redirects(0).user_agent(concat!("Suplik/", env!("CARGO_PKG_VERSION")))
            .tls_config(crate::update::tls())
            .timeout_connect(Some(Duration::from_secs(8))).timeout_recv_response(Some(Duration::from_secs(12))).timeout_global(Some(Duration::from_secs(25)))
            .build().into();
        let state = State { edition: std::fs::read(dir.join("edition.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()), ..Default::default() };
        Self { dir, source: source.into(), cap, agent, state: Mutex::new(state), turn: Condvar::new(), asking: Mutex::new(()) }
    }
    fn state(&self) -> MutexGuard<'_, State> { self.state.lock().unwrap_or_else(|e| e.into_inner()) }

    /// Tiles in view right now. Everything else that waits or downloads is dropped.
    pub fn want(&self, tiles: Vec<Tile>) {
        self.state().wanted = tiles.into_iter().filter(|t| valid(*t)).take(256).collect();
        self.turn.notify_all();
    }
    /// An unpacked tile from disk or from the internet. Blocks, so call it from a thread that may wait.
    pub fn tile(&self, t: Tile) -> Result<Vec<u8>, String> {
        if !valid(t) { return Err("There is no such tile.".into()) }
        if let Some(b) = self.cached(t, true) { return Ok(b) }
        {
            let mut s = self.state();
            loop {
                if !s.wanted.contains(&t) { return Err("LATE".into()) }
                if s.rest.is_some_and(|r| r > Instant::now()) { drop(s); return self.cached(t, false).ok_or("OFFLINE".into()) }
                if s.running < PARALLEL { s.running += 1; break }
                s = self.turn.wait(s).unwrap_or_else(|e| e.into_inner());
            }
        }
        let r = self.download(t);
        let mut s = self.state();
        s.running -= 1;
        match &r {
            Ok(_) => { s.failures = 0; s.rest = None }
            Err(e) if e == "LATE" => {}
            // Without internet ask again after half a minute, then less and less often.
            Err(e) => {
                eprintln!("Streets: {e}");
                if s.rest.is_none_or(|r| r <= Instant::now()) {
                    s.rest = Some(Instant::now() + Duration::from_secs(30 << s.failures.min(5)));
                    s.failures += 1;
                }
            }
        }
        drop(s);
        self.turn.notify_all();
        match r {
            Err(e) if e != "LATE" => self.cached(t, false).ok_or("OFFLINE".into()),
            r => r,
        }
    }
    fn editions(&self) -> Vec<u64> {
        let mut days: Vec<u64> = std::fs::read_dir(&self.dir).into_iter().flatten().flatten().filter_map(|e| e.file_name().to_str()?.parse().ok()).collect();
        days.sort_by(|a, b| b.cmp(a));
        days
    }
    fn file(&self, day: u64, (z, x, y): Tile) -> PathBuf { self.dir.join(day.to_string()).join(z.to_string()).join(format!("{x}-{y}.pbf")) }
    /// The time of the file says when it was last looked at, so that the least used go first.
    fn cached(&self, t: Tile, fresh: bool) -> Option<Vec<u8>> {
        let today = now() / 86400;
        self.editions().into_iter().filter(|day| !fresh || day + GOOD_FOR >= today).find_map(|day| {
            let file = self.file(day, t);
            let Some(b) = unpack(&std::fs::read(&file).ok()?) else { let _ = std::fs::remove_file(&file); return None };
            if let Ok(f) = std::fs::File::options().write(true).open(&file) { let _ = f.set_modified(SystemTime::now()); }
            Some(b)
        })
    }
    fn get(&self, url: &str, kind: &str, limit: u64, wanted: impl Fn() -> bool) -> Result<Vec<u8>, String> {
        let mut r = self.agent.get(url).header("accept-encoding", "gzip").call().map_err(|e| format!("{url}: {e}"))?;
        if r.status() != 200 { return Err(format!("{url}: status {}", r.status())) }
        let mime = r.headers().get("content-type").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
        if !mime.starts_with(kind) { return Err(format!("{url}: unexpected type {mime}")) }
        let (mut out, mut part) = (vec![], [0; 32 << 10]);
        let mut body = r.body_mut().as_reader();
        loop {
            if !wanted() { return Err("LATE".into()) }
            let n = body.read(&mut part).map_err(|e| format!("{url}: {e}"))?;
            if n == 0 { return Ok(out) }
            out.extend(&part[..n]);
            if out.len() as u64 > limit { return Err(format!("{url}: too large")) }
        }
    }
    /// Address of the current edition, asked for at most once an hour as its headers say.
    fn edition(&self) -> Result<Edition, String> {
        let _one = self.asking.lock().unwrap_or_else(|e| e.into_inner()); // the others wait for its answer
        let old = self.state().edition.clone();
        if let Some(e) = &old && e.checked <= now() && e.checked + 3600 > now() && e.tiles.starts_with(&self.source) { return Ok(e.clone()) }
        let b = unpack(&self.get(&format!("{}/planet", self.source), "application/json", 1 << 20, || true)?).ok_or("Damaged description of the map.")?;
        let v: serde_json::Value = serde_json::from_slice(&b).map_err(|e| e.to_string())?;
        let tiles = v["tiles"][0].as_str().unwrap_or_default().to_string();
        if !tiles.starts_with(&format!("{}/", self.source)) || !tiles.contains("{z}/{x}/{y}") { return Err("Unexpected address of the map.".into()) }
        let day = old.filter(|o| o.tiles == tiles && o.day + GOOD_FOR >= now() / 86400).map_or(now() / 86400, |o| o.day);
        let e = Edition { tiles, checked: now(), day };
        let _ = save(&self.dir.join("edition.json"), &serde_json::to_vec(&e).unwrap());
        self.state().edition = Some(e.clone());
        Ok(e)
    }
    fn download(&self, t: Tile) -> Result<Vec<u8>, String> {
        let e = self.edition()?;
        let url = e.tiles.replace("{z}", &t.0.to_string()).replace("{x}", &t.1.to_string()).replace("{y}", &t.2.to_string());
        let packed = self.get(&url, "application/vnd.mapbox-vector-tile", MAX_PACKED, || self.state().wanted.contains(&t))?;
        let b = unpack(&packed).ok_or_else(|| format!("{url}: damaged"))?;
        // A full disk is no reason not to show the streets.
        if save(&self.file(e.day, t), &packed).is_ok() { self.trim(packed.len() as u64) }
        Ok(b)
    }
    fn trim(&self, added: u64) {
        let mut s = self.state();
        if let Some(used) = &mut s.used { *used += added; if *used <= self.cap { return } }
        let mut files = vec![];
        for day in self.editions() {
            for z in std::fs::read_dir(self.dir.join(day.to_string())).into_iter().flatten().flatten() {
                for f in std::fs::read_dir(z.path()).into_iter().flatten().flatten() {
                    if let Ok(m) = f.metadata() { files.push((m.modified().unwrap_or(UNIX_EPOCH), m.len(), f.path())) }
                }
            }
        }
        let mut used: u64 = files.iter().map(|f| f.1).sum();
        if used > self.cap {
            files.sort();
            for (_, size, path) in files {
                if used <= self.cap / 10 * 9 { break }
                if std::fs::remove_file(path).is_ok() { used -= size }
            }
        }
        s.used = Some(used);
    }
}
