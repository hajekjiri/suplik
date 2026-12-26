//! Keeps the cache in sync with the disk: a fast differential scan plus live change watching.
use crate::db::{Db, Known, Rec, is_gone};
use crate::duplicates::Copies;
use crate::{disks, meta, rules::Rules};
use notify::{RecursiveMode, Watcher};
use rayon::prelude::*;
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::fs::Metadata;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, mpsc};
use std::time::{Duration, Instant, UNIX_EPOCH};

#[derive(Clone, Default, Serialize)]
pub struct Progress { pub scanning: bool, pub found: usize, pub videos: usize, pub folder: String, pub unreadable: usize, pub finished: bool }

pub struct Library {
    db: Mutex<Db>,
    ui: Mutex<Db>,
    files: Mutex<Db>,
    pub rules: Rules,
    pub copies: Copies,
    progress: Mutex<Progress>,
    rev: AtomicU64,
    roots: Mutex<Vec<String>>,
    wake: Mutex<Option<mpsc::Sender<()>>>,
    closed: AtomicBool,
}
/// Roots, hidden folders, what is already cached, and the minimum size.
type Context<'s> = (&'s [String], &'s [String], &'s HashMap<String, Known>, i64);
/// Measured on 20,000 photos: 4 threads 0.28 s, 8 threads 0.6 s, 14 threads over 1 s. More threads get in each other's way.
const DISK_THREADS: usize = 4;
pub fn threads() -> usize { std::thread::available_parallelism().map_or(4, |n| n.get()) }
enum Found { Same(i64), New(Rec) }

impl Library {
    pub fn new(db: Db, ui: Db, files: Db, copies: Db, rules: Rules) -> Arc<Self> {
        Arc::new(Self { db: Mutex::new(db), ui: Mutex::new(ui), files: Mutex::new(files), copies: Copies::new(copies), rules, progress: Default::default(), rev: AtomicU64::new(1), roots: Default::default(), wake: Default::default(), closed: AtomicBool::new(false) })
    }
    pub fn db(&self) -> MutexGuard<'_, Db> { self.db.lock().unwrap_or_else(|e| e.into_inner()) }
    /// The window and the thumbnails read through their own connections, so neither waits for writes or for the other.
    pub fn ui(&self) -> MutexGuard<'_, Db> { self.ui.lock().unwrap_or_else(|e| e.into_inner()) }
    pub fn files(&self) -> MutexGuard<'_, Db> { self.files.lock().unwrap_or_else(|e| e.into_inner()) }
    pub fn rev(&self) -> u64 { self.rev.load(Relaxed) }
    pub fn touch(&self) { self.rev.fetch_add(1, Relaxed); }
    pub fn progress(&self) -> Progress { self.progress.lock().unwrap().clone() }
    pub fn close(&self) { self.closed.store(true, Relaxed); self.rescan() }
    pub(crate) fn is_closed(&self) -> bool { self.closed.load(Relaxed) }

    pub fn configured(&self) -> bool { self.whole() || !self.folders().is_empty() }
    pub fn whole(&self) -> bool { self.db().get("whole").unwrap_or(false) }
    pub fn folders(&self) -> Vec<String> { self.db().get("folders").unwrap_or_default() }
    pub fn excluded(&self) -> Vec<String> { self.db().get("excluded").unwrap_or_default() }
    pub fn min_size(&self) -> i64 { self.db().get("min_size").unwrap_or(20_000) }

    fn wanted_roots(&self) -> Vec<String> {
        let mut all = if self.whole() { disks::whole_computer(&self.rules.home) } else { vec![] };
        all.extend(self.folders());
        all.retain(|r| Path::new(r).is_dir());
        let ex = self.excluded();
        let mut out: Vec<String> = vec![];
        for (i, r) in all.iter().enumerate() {
            let covered = all.iter().enumerate().any(|(j, o)| i != j && (self.rules.key(o) != self.rules.key(r) || j < i) && self.rules.included(r, std::slice::from_ref(o), &ex, true));
            if !covered { out.push(r.clone()) }
        }
        out.sort();
        out
    }
    /// Requests a disk scan; it runs in the background.
    pub fn rescan(&self) {
        if let Some(w) = &*self.wake.lock().unwrap() { let _ = w.send(()); }
    }
    pub fn start(self: &Arc<Self>) {
        let (wake_tx, wake_rx) = mpsc::channel();
        *self.wake.lock().unwrap() = Some(wake_tx);
        let (ev_tx, ev_rx) = mpsc::channel::<Option<String>>();
        let lib = self.clone();
        std::thread::spawn(move || lib.events_loop(ev_rx));
        let lib = self.clone();
        std::thread::spawn(move || lib.scan_loop(wake_rx, ev_tx));
        let lib = self.clone();
        std::thread::spawn(move || lib.copies_loop());
    }
    fn scan_loop(self: Arc<Self>, wake: mpsc::Receiver<()>, events: mpsc::Sender<Option<String>>) {
        let lib = self.clone();
        let mut watcher = notify::recommended_watcher(move |e: notify::Result<notify::Event>| {
            let Ok(e) = e else { let _ = events.send(None); return };
            if e.kind.is_access() { return }
            // Under load the system may drop events; a full scan then catches up.
            if e.need_rescan() { let _ = events.send(None); }
            for p in e.paths { if let Some(p) = p.to_str() { let _ = events.send(Some(p.to_string())); } }
        }).ok();
        let mut watched: HashSet<String> = HashSet::new();
        let mut last = Instant::now();
        let mut first = true;
        loop {
            // Every 10 s check whether a disk appeared or vanished; every 30 minutes rescan everything to be safe.
            let asked = !first && wake.recv_timeout(Duration::from_secs(10)).is_ok();
            if lib.is_closed() { return }
            while wake.try_recv().is_ok() {}
            let roots = lib.wanted_roots();
            let changed = *lib.roots.lock().unwrap() != roots;
            if !(first || asked || changed || last.elapsed() > Duration::from_secs(1800)) { continue }
            *lib.roots.lock().unwrap() = roots.clone();
            if let Some(w) = &mut watcher {
                let now: HashSet<String> = roots.iter().cloned().collect();
                for r in watched.difference(&now) { let _ = w.unwatch(Path::new(r)); }
                watched.retain(|r| now.contains(r));
                for r in &roots { if !watched.contains(r) && w.watch(Path::new(r), RecursiveMode::Recursive).is_ok() { watched.insert(r.clone()); } }
            }
            if first && !lib.configured() { first = false; continue }
            first = false;
            if let Err(e) = lib.scan() { eprintln!("Scan failed: {e}") }
            last = Instant::now();
        }
    }
    fn events_loop(self: Arc<Self>, rx: mpsc::Receiver<Option<String>>) {
        while let Ok(first) = rx.recv() {
            if self.is_closed() { return }
            std::thread::sleep(Duration::from_millis(350)); // handle a burst of changes together
            let mut paths = HashSet::new();
            let mut all = false;
            for e in std::iter::once(first).chain(rx.try_iter()) {
                match e { Some(p) => { paths.insert(p); } None => all = true }
            }
            let (roots, ex) = (self.roots.lock().unwrap().clone(), self.excluded());
            paths.retain(|p| self.rules.included(p, &roots, &ex, false));
            if all || paths.len() > 5000 { self.rescan(); continue }
            if !paths.is_empty() && let Err(e) = self.handle(paths, &roots, &ex) { eprintln!("Could not process a disk change: {e}") }
        }
    }
    fn handle(&self, paths: HashSet<String>, roots: &[String], ex: &[String]) -> rusqlite::Result<()> {
        let min = self.min_size();
        let (mut found, mut lost, mut dirs) = (vec![], vec![], vec![]);
        for p in paths {
            match std::fs::symlink_metadata(&p) {
                Ok(m) if m.is_dir() => if self.rules.included(&p, roots, ex, true) { dirs.push(p) },
                Ok(m) if m.is_file() && self.rules.is_media(&p) => if m.len() as i64 >= min { found.push((p, m)) } else { lost.push(p) },
                Err(e) if is_gone(&e) => lost.push(p),
                _ => {}
            }
        }
        let mut recs: Vec<Rec> = found.into_par_iter().map(|(p, m)| record(p, &m)).collect();
        let known = if dirs.is_empty() { HashMap::new() } else { self.db().known()? };
        if !dirs.is_empty() {
            let (tx, rx) = mpsc::channel();
            self.walk(dirs, roots, ex, &known, tx);
            recs.extend(rx.into_iter().filter_map(|f| if let Found::New(r) = f { Some(r) } else { None }));
        }
        // New paths first, vanished ones after: that is how a move keeps its tags.
        for chunk in recs.chunks(300) { self.db().apply(chunk)?; }
        let mut changed = !recs.is_empty();
        if !lost.is_empty() {
            let lost: HashSet<String> = lost.iter().map(|p| self.rules.key(p)).collect();
            let folders: Vec<&String> = lost.iter().filter(|p| !self.rules.is_media(p)).collect();
            let mut rows = self.db().present()?;
            rows.retain(|(_, p)| { let k = self.rules.key(p); lost.contains(&k) || folders.iter().any(|d| self.rules.under_key(d, &k)) });
            changed |= self.drop_gone(rows, roots, ex, min)?;
        }
        if changed { self.touch() }
        Ok(())
    }
    /// Removes files using `how` and returns the ids of those still on disk.
    /// The record and its tags stay in the database, so a photo restored from the trash comes back with them.
    pub fn remove(&self, ids: &[i64], how: impl Fn(&[PathBuf])) -> rusqlite::Result<Vec<i64>> {
        let _alone = self.copies.deleting();
        let files = { let db = self.files(); ids.iter().filter_map(|id| Some((*id, db.file(*id)?.path.into()))).collect() };
        self.remove_files(files, how)
    }
    pub(crate) fn remove_files(&self, files: Vec<(i64, PathBuf)>, how: impl Fn(&[PathBuf])) -> rusqlite::Result<Vec<i64>> {
        for part in files.chunks(100) { how(&part.iter().map(|f| f.1.clone()).collect::<Vec<_>>()) }
        let (gone, left): (Vec<_>, Vec<_>) = files.iter().partition(|(_, p)| std::fs::symlink_metadata(p).is_err_and(|e| is_gone(&e)));
        self.db().mark_missing(&gone.iter().map(|f| f.0).collect::<Vec<_>>())?;
        self.touch();
        Ok(left.iter().map(|f| f.0).collect())
    }
    /// Before a photo is marked as gone, check the disk itself. Its tags stay in the database.
    fn drop_gone(&self, rows: Vec<(i64, String)>, roots: &[String], ex: &[String], min: i64) -> rusqlite::Result<bool> {
        let ids: Vec<i64> = rows.into_par_iter().filter(|(_, p)| {
            !self.rules.included(p, roots, ex, false) || match std::fs::symlink_metadata(p) {
                Ok(m) => (m.len() as i64) < min,
                Err(e) => is_gone(&e), // “access denied” does not mean gone
            }
        }).map(|r| r.0).collect();
        self.db().mark_missing(&ids)?;
        Ok(!ids.is_empty())
    }
    fn walk(&self, start: Vec<String>, roots: &[String], ex: &[String], known: &HashMap<String, Known>, out: mpsc::Sender<Found>) {
        let Ok(pool) = rayon::ThreadPoolBuilder::new().num_threads(threads().min(DISK_THREADS)).build() else { return };
        let min = self.min_size();
        pool.scope(|s| for d in start {
            let out = out.clone();
            s.spawn(move |s| self.walk_dir(s, d, (roots, ex, known, min), out));
        });
    }
    fn walk_dir<'s>(&'s self, s: &rayon::Scope<'s>, dir: String, c: Context<'s>, out: mpsc::Sender<Found>) {
        if self.is_closed() { return }
        let entries = match std::fs::read_dir(&dir) {
            Ok(e) => e,
            Err(e) => { if !is_gone(&e) { self.progress.lock().unwrap().unreadable += 1 } return }
        };
        // Entries in chunks, so that even one folder with thousands of photos keeps all threads busy.
        let mut entries = entries.flatten().peekable();
        while entries.peek().is_some() {
            let chunk: Vec<_> = entries.by_ref().take(64).collect();
            let out = out.clone();
            s.spawn(move |s| for e in chunk { self.walk_entry(s, e, c, &out) });
        }
        self.progress.lock().unwrap().folder = dir;
    }
    fn walk_entry<'s>(&'s self, s: &rayon::Scope<'s>, e: std::fs::DirEntry, c: Context<'s>, out: &mpsc::Sender<Found>) {
        let (roots, ex, known, min) = c;
        let (Ok(t), Ok(p)) = (e.file_type(), e.path().into_os_string().into_string()) else { return };
        if t.is_dir() {
            if self.rules.skip_dir(&p) && !roots.contains(&p) || ex.iter().any(|x| self.rules.under(x, &p)) { return }
            let out = out.clone();
            s.spawn(move |s| self.walk_dir(s, p, c, out));
        } else if t.is_file() && self.rules.is_media(&p) {
            let Ok(m) = e.metadata() else { return };
            if (m.len() as i64) < min { return }
            if self.rules.is_video(&p) { self.progress.lock().unwrap().videos += 1 }
            let _ = out.send(match known.get(&self.rules.key(&p)) {
                Some(k) if !k.missing && k.path == p && k.size == m.len() as i64 && k.mtime == mtime(&m) && k.offline == offline(&m) && (k.gps || k.offline) => Found::Same(k.id),
                _ => Found::New(record(p, &m)),
            });
        }
    }
    /// Walks all roots. Unchanged photos are not read, only their size and time are compared.
    /// The exception are photos known from 1.0.0: once, to learn their position.
    pub fn scan(&self) -> rusqlite::Result<()> {
        let roots = self.wanted_roots();
        *self.roots.lock().unwrap() = roots.clone();
        let ex = self.excluded();
        *self.progress.lock().unwrap() = Progress { scanning: true, ..Default::default() };
        let known = self.db().known()?;
        let (tx, rx) = mpsc::channel();
        let result = std::thread::scope(|s| {
            s.spawn(|| self.walk(roots.clone(), &roots, &ex, &known, tx));
            let (mut seen, mut batch, mut last) = (HashSet::new(), vec![], Instant::now());
            loop {
                let msg = rx.recv_timeout(Duration::from_millis(200));
                let end = matches!(msg, Err(mpsc::RecvTimeoutError::Disconnected));
                match msg {
                    Ok(Found::Same(id)) => { seen.insert(id); self.progress.lock().unwrap().found += 1 }
                    Ok(Found::New(r)) => { batch.push(r); self.progress.lock().unwrap().found += 1 }
                    _ => {}
                }
                if !batch.is_empty() && (end || batch.len() >= 300 || last.elapsed() > Duration::from_millis(400)) {
                    seen.extend(self.db().apply(&batch)?);
                    batch.clear();
                    last = Instant::now();
                    self.touch();
                }
                if end { return Ok(seen) }
            }
        });
        let done = result.and_then(|seen: HashSet<i64>| {
            if self.is_closed() { return Ok(()) }
            let mut rows = self.db().present()?;
            rows.retain(|r| !seen.contains(&r.0));
            self.drop_gone(rows, &roots, &ex, self.min_size())?;
            Ok(())
        });
        let mut p = self.progress.lock().unwrap();
        (p.scanning, p.finished) = (false, true);
        drop(p);
        self.touch();
        done
    }
}
pub(crate) fn mtime(m: &Metadata) -> i64 {
    m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos() as i64)
}
/// A cloud-only file (OneDrive, iCloud). It must not be read, that would start a download.
#[cfg(windows)]
pub(crate) fn offline(m: &Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    m.file_attributes() & (0x1000 | 0x40000 | 0x400000) != 0
}
#[cfg(target_os = "macos")]
pub(crate) fn offline(m: &Metadata) -> bool {
    use std::os::macos::fs::MetadataExt;
    m.st_flags() & 0x4000_0000 != 0
}
#[cfg(not(any(windows, target_os = "macos")))]
pub(crate) fn offline(_: &Metadata) -> bool { false }

fn record(path: String, m: &Metadata) -> Rec {
    let offline = offline(m);
    let meta = (!offline).then(|| meta::read(Path::new(&path))).flatten();
    Rec { size: m.len() as i64, mtime: mtime(m), offline, meta, path }
}
