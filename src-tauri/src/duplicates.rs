//! Byte-identical photos and videos: finding them in the background, suggesting what to keep, and cleaning up safely.
//! The golden rule: a copy goes only after another copy was read and found equal right before.
use crate::db::{Db, LIVE as MOVING, turned_version};
use crate::library::{Library, mtime, offline};
use crate::rules::{Os, Rules, fold};
use rusqlite::{OptionalExtension, Result, params};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{Read, Result as Io, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// A hash holds only for the size and time it was computed from, so an edited file is simply read again.
/// `kept_copies` are those the user decided to leave alone; a copy that appears later is offered again.
pub const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS hashes(
  photo_id INTEGER PRIMARY KEY REFERENCES photos(id) ON DELETE CASCADE,
  size INTEGER NOT NULL, mtime INTEGER NOT NULL, head BLOB NOT NULL, full BLOB);
CREATE TABLE IF NOT EXISTS kept_copies(photo_id INTEGER PRIMARY KEY REFERENCES photos(id) ON DELETE CASCADE, full BLOB NOT NULL);
";
/// Present photos with a hash that still holds.
const LIVE: &str = "hashes h JOIN photos p ON p.id=h.photo_id AND p.size=h.size AND p.mtime=h.mtime AND p.missing=0 AND p.offline=0";
/// Enough to tell apart photos that only happen to be equally large, such as RAW files from one camera.
const HEAD: u64 = 16 << 10;
/// Of larger files (mostly videos) only samples are read in the background. Whole gigabytes are compared only right before a deletion.
const LARGE: i64 = 64 << 20;
const SAMPLES: u64 = 32;
/// Files checked and deleted together. Small, so that little time passes between the check and the deletion.
const BATCH: usize = 25;

// ---- which copy stays ----
pub struct Candidate<'a> { pub path: &'a str, pub tagged: bool, pub mtime: i64, pub disk: u64, pub home: bool, pub kept: bool }

#[derive(Debug, PartialEq)]
pub struct Choice { pub index: usize, /** suggested for deletion */ pub drop: bool, /** on another disk or in a cloud the first one is not in */ pub away: bool }
/// The order in which copies deserve to stay; the first one always does.
/// Copies on another disk or in a cloud are usually a deliberate backup, so they are not suggested for deletion.
/// The other way round is fine: Pictures in Windows are often in OneDrive, and then the copy in Downloads is the needless one.
pub fn suggest(rules: &Rules, copies: &[Candidate]) -> Vec<Choice> {
    let clouds: Vec<Option<String>> = copies.iter().map(|c| Some(rules.key(rules.cloud(rules.parent(c.path)?)?.root))).collect();
    let mut order: Vec<usize> = (0..copies.len()).collect();
    order.sort_by_cached_key(|i| {
        let c = &copies[*i];
        let (dir, name) = (rules.parent(c.path).unwrap_or(""), rules.name(c.path));
        let backup = dir.split(rules.sep()).any(|d| has_word(d, &["zaloha", "zalohy", "backup", "backups", "kopie", "copy"]));
        let named = !backup && !rules.suggest(c.path).is_empty();
        (!c.kept, !c.tagged, !named, backup, clouds[*i].is_none(), copy_name(name), c.mtime, name.len(), c.path.len(), c.path)
    });
    // The computer itself goes before other disks.
    let disk = order.iter().find(|i| copies[**i].home).or(order.first()).map(|i| copies[*i].disk);
    order.sort_by_key(|i| Some(copies[*i].disk) != disk);
    let first = order.first().map(|i| &clouds[*i]);
    order.iter().enumerate().map(|(n, i)| {
        let away = Some(copies[*i].disk) != disk || clouds[*i].is_some() && Some(&clouds[*i]) != first;
        Choice { index: *i, drop: n > 0 && !copies[*i].kept && !away, away }
    }).collect()
}
fn has_word(text: &str, words: &[&str]) -> bool { fold(text).split(|c: char| !c.is_alphanumeric()).any(|w| words.contains(&w)) }
/// “IMG (1).jpg”, “IMG – kopie.jpg”, “Copy of IMG.jpg”
fn copy_name(name: &str) -> bool {
    let stem = name.rsplit_once('.').map_or(name, |n| n.0).trim_end();
    let numbered = stem.strip_suffix(')').and_then(|s| s.rsplit_once('(')).is_some_and(|(_, n)| (1..=3).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_digit()));
    numbered || has_word(stem, &["kopie", "copy"])
}
/// Where a file is, in words: “Stažené”, “Obrázky › Svatba”, “Disk E: › Záloha”, “OneDrive › Obrázky”.
pub fn place(rules: &Rules, path: &str) -> String {
    let dir = rules.parent(path).unwrap_or(path);
    // The system shows these under Czech names, on disk they are in English.
    const CZECH: [(&str, &str); 5] = [("downloads", "Stažené"), ("pictures", "Obrázky"), ("desktop", "Plocha"), ("documents", "Dokumenty"), ("movies", "Filmy")];
    let czech = |parts: &mut Vec<&str>| if let Some(p) = parts.first_mut() && let Some(c) = CZECH.iter().find(|c| c.0 == p.to_lowercase()) { *p = c.1 };
    if let Some(mut c) = rules.cloud(dir) {
        czech(&mut c.rest);
        c.rest.insert(0, &c.name);
        return short(&c.rest);
    }
    if !rules.home.is_empty() && rules.under(&rules.home, dir) {
        let mut parts: Vec<&str> = dir.split(rules.sep()).skip(rules.home.trim_end_matches(rules.sep()).split(rules.sep()).count()).filter(|p| !p.is_empty()).collect();
        czech(&mut parts);
        return if parts.is_empty() { "Domovská složka".into() } else { short(&parts) };
    }
    let mut parts: Vec<String> = dir.split(rules.sep()).filter(|p| !p.is_empty()).map(Into::into).collect();
    if rules.os == Os::Windows && parts.first().is_some_and(|p| p.ends_with(':')) { parts[0] = format!("Disk {}", parts[0]) }
    if rules.os == Os::Mac && parts.len() > 1 && parts[0] == "Volumes" { parts.remove(0); parts[0] = format!("Disk {}", parts[0]) }
    if parts.is_empty() { "Hlavní složka disku".into() } else { short(&parts.iter().map(|p| &**p).collect::<Vec<_>>()) }
}
/// The beginning and the end of a long path say the most.
fn short(parts: &[&str]) -> String {
    match parts { [first, _, _, .., a, b] => format!("{first} › … › {a} › {b}"), _ => parts.join(" › ") }
}

// ---- reading files ----
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct FileId { disk: u64, file: u128 }
/// What the disk says about a file right now. Symlinks are followed, so a link and its target are one file.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Look { file: FileId, size: i64, mtime: i64, offline: bool }
fn look(p: &Path) -> Option<Look> {
    let m = std::fs::metadata(p).ok().filter(|m| m.is_file())?;
    let file = file_id(p, &m)?;
    Some(Look { file, size: m.len() as i64, mtime: mtime(&m), offline: offline(&m) })
}
#[cfg(unix)]
fn file_id(_: &Path, m: &std::fs::Metadata) -> Option<FileId> {
    use std::os::unix::fs::MetadataExt;
    Some(FileId { disk: m.dev(), file: m.ino().into() })
}
#[cfg(windows)]
fn file_id(p: &Path, _: &std::fs::Metadata) -> Option<FileId> {
    use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
    use windows::Win32::{Foundation::HANDLE, Storage::FileSystem::{BY_HANDLE_FILE_INFORMATION, FILE_ID_INFO, FileIdInfo, GetFileInformationByHandle, GetFileInformationByHandleEx}};
    let f = std::fs::OpenOptions::new().access_mode(0).open(p).ok()?; // no access to the content, so nothing is downloaded
    let h = HANDLE(f.as_raw_handle());
    unsafe {
        let mut i = FILE_ID_INFO::default();
        if GetFileInformationByHandleEx(h, FileIdInfo, &mut i as *mut _ as *mut _, size_of::<FILE_ID_INFO>() as u32).is_ok() {
            return Some(FileId { disk: i.VolumeSerialNumber, file: u128::from_le_bytes(i.FileId.Identifier) });
        }
        // FAT and exFAT know only the older call
        let mut i = BY_HANDLE_FILE_INFORMATION::default();
        GetFileInformationByHandle(h, &mut i).ok()?;
        Some(FileId { disk: i.dwVolumeSerialNumber.into(), file: u128::from(i.nFileIndexHigh) << 32 | u128::from(i.nFileIndexLow) })
    }
}
/// Hash of the beginning, or of everything. `None` if the file is not the one we know or must not be read.
fn hash(p: &Path, size: i64, mtime: i64, limit: u64) -> Option<Vec<u8>> {
    let before = look(p).filter(|l| !l.offline && l.size == size && l.mtime == mtime)?;
    let (mut f, mut sum, mut buf) = (File::open(p).ok()?.take(limit), Sha256::new(), vec![0; 256 << 10]);
    loop { match f.read(&mut buf).ok()? { 0 => break, n => sum.update(&buf[..n]) } }
    (look(p) == Some(before)).then(|| sum.finalize().to_vec())
}
/// Samples spread evenly over a large file, the very end included.
fn sampled(p: &Path, size: i64, mtime: i64) -> Option<Vec<u8>> {
    let before = look(p).filter(|l| !l.offline && l.size == size && l.mtime == mtime)?;
    let (mut f, mut sum, mut buf) = (File::open(p).ok()?, Sha256::new_with_prefix(b"samples"), vec![0; 256 << 10]);
    let last = (size as u64).checked_sub(buf.len() as u64)?;
    for i in 0..=SAMPLES {
        f.seek(SeekFrom::Start(last / SAMPLES * i + if i == SAMPLES { last % SAMPLES } else { 0 })).ok()?;
        f.read_exact(&mut buf).ok()?;
        sum.update(&buf);
    }
    (look(p) == Some(before)).then(|| sum.finalize().to_vec())
}
/// An interrupted comparison is an error: nothing may be deleted because of it.
fn same_content(a: &Path, b: &Path, stop: &AtomicBool) -> Io<bool> {
    let (mut a, mut b) = (File::open(a)?, File::open(b)?);
    let (mut x, mut y) = (vec![0; 256 << 10], vec![0; 256 << 10]);
    loop {
        if stop.load(Relaxed) { return Err(std::io::ErrorKind::Interrupted.into()) }
        let n = a.read(&mut x)?;
        if n == 0 { return Ok(b.read(&mut y[..1])? == 0) }
        match b.read_exact(&mut y[..n]) {
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(false),
            r => r?,
        }
        if x[..n] != y[..n] { return Ok(false) }
    }
}
/// One disk can be connected twice under different names and then nothing else gives it away: does a new file next to one show up next to the other?
/// `None` if nothing can be written there, and then nothing could be deleted either.
pub fn same_folder(a: &Path, b: &Path) -> Option<bool> {
    let name = format!(".suplik-{}-{}", std::process::id(), std::time::UNIX_EPOCH.elapsed().ok()?.as_nanos());
    let probe = a.parent()?.join(&name);
    File::create_new(&probe).ok()?;
    let same = b.parent()?.join(&name).exists();
    let _ = std::fs::remove_file(&probe);
    Some(same)
}
/// Reading for hashes steps aside for everything else the disk is asked for.
fn step_aside() {
    #[cfg(target_os = "macos")]
    {
        unsafe extern "C" { fn setiopolicy_np(kind: i32, scope: i32, policy: i32) -> i32; }
        unsafe { setiopolicy_np(0, 1, 4); } // disk, this thread, utility
    }
    #[cfg(windows)]
    {
        use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_MODE_BACKGROUND_BEGIN};
        let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN) };
    }
}

// ---- database ----
struct Job { id: i64, path: String, size: i64, mtime: i64 }
struct Row { full: Vec<u8>, id: i64, path: String, name: String, size: i64, mtime: i64, sort: i64, kept: bool, turn: i64 }
impl Db {
    fn jobs(&self, sql: &str) -> Result<Vec<Job>> {
        self.con.prepare_cached(sql)?.query_map([], |r| Ok(Job { id: r.get(0)?, path: r.get(1)?, size: r.get(2)?, mtime: r.get(3)? }))?.collect()
    }
    /// Only photos that share their size with another one are worth opening.
    fn without_head(&self) -> Result<Vec<Job>> {
        self.jobs(&format!("SELECT p.id,p.path,p.size,p.mtime FROM photos p WHERE p.missing=0 AND p.offline=0 AND p.size>0 AND p.id NOT IN ({MOVING})
            AND p.size IN (SELECT size FROM photos WHERE missing=0 AND offline=0 GROUP BY size HAVING count(*)>1)
            AND NOT EXISTS(SELECT 1 FROM hashes h WHERE h.photo_id=p.id AND h.size=p.size AND h.mtime=p.mtime) ORDER BY p.path"))
    }
    /// And only those that also begin the same are read whole.
    fn without_full(&self) -> Result<Vec<Job>> {
        self.jobs(&format!("SELECT p.id,p.path,p.size,p.mtime FROM {LIVE} WHERE h.full IS NULL
            AND (h.size,h.head) IN (SELECT h.size,h.head FROM {LIVE} GROUP BY 1,2 HAVING count(*)>1) ORDER BY p.path"))
    }
    fn set_heads(&mut self, done: &[(Job, Vec<u8>)]) -> Result<()> {
        self.tx(|db| done.iter().try_for_each(|(j, head)| {
            let full = (j.size <= HEAD as i64).then_some(head);
            db.con.prepare_cached("INSERT OR REPLACE INTO hashes VALUES(?,?,?,?,?)")?.execute(params![j.id, j.size, j.mtime, head, full]).map(|_| ())
        }))
    }
    fn set_full(&self, j: &Job, full: &[u8]) -> Result<()> {
        self.con.prepare_cached("UPDATE hashes SET full=? WHERE photo_id=? AND size=? AND mtime=?")?.execute(params![full, j.id, j.size, j.mtime]).map(|_| ())
    }
    fn copies(&self) -> Result<Vec<Row>> {
        self.con.prepare_cached(&format!("SELECT h.full,p.id,p.path,p.name,p.size,p.mtime,p.sort,EXISTS(SELECT 1 FROM kept_copies k WHERE k.photo_id=p.id AND k.full=h.full),p.turn
            FROM {LIVE} WHERE p.id NOT IN ({MOVING}) AND h.full IN (SELECT h.full FROM {LIVE} WHERE h.full IS NOT NULL GROUP BY 1 HAVING count(*)>1) ORDER BY h.full,p.id"))?
            .query_map([], |r| Ok(Row { full: r.get(0)?, id: r.get(1)?, path: r.get(2)?, name: r.get(3)?, size: r.get(4)?, mtime: r.get(5)?, sort: r.get(6)?, kept: r.get(7)?, turn: r.get(8)? }))?.collect()
    }
    fn tag_names(&self, ids: &[i64]) -> Result<HashMap<i64, Vec<String>>> {
        let mut out: HashMap<i64, Vec<String>> = HashMap::new();
        let mut st = self.con.prepare_cached("SELECT x.photo_id,t.name FROM photo_tags x JOIN tags t ON t.id=x.tag_id WHERE x.photo_id IN (SELECT value FROM json_each(?)) ORDER BY t.key")?;
        for r in st.query_map([serde_json::to_string(ids).unwrap()], |r| Ok((r.get(0)?, r.get(1)?)))? { let (id, name) = r?; out.entry(id).or_default().push(name) }
        Ok(out)
    }
    fn leave(&mut self, ids: &[i64]) -> Result<()> {
        self.tx(|db| ids.iter().try_for_each(|id| db.con.execute("INSERT OR REPLACE INTO kept_copies SELECT photo_id,full FROM hashes WHERE photo_id=? AND full IS NOT NULL", [id]).map(|_| ())))
    }
    fn offer(&mut self, ids: &[i64]) -> Result<()> {
        if ids.is_empty() { return self.con.execute("DELETE FROM kept_copies", []).map(|_| ()) }
        self.tx(|db| ids.iter().try_for_each(|id| db.con.execute("DELETE FROM kept_copies WHERE photo_id=?", [id]).map(|_| ())))
    }
    /// If all these records are known copies of one photo, the one with the most tags speaks for them all, or among equals the one the user turned.
    pub(crate) fn richest_copy(&self, ids: &[i64]) -> Result<Option<i64>> {
        let j = serde_json::to_string(ids).unwrap();
        let (n, kinds): (i64, i64) = self.con.query_row("SELECT count(*),count(DISTINCT h.full) FROM hashes h JOIN photos p ON p.id=h.photo_id AND p.size=h.size AND p.mtime=h.mtime
            WHERE h.full IS NOT NULL AND p.id IN (SELECT value FROM json_each(?))", [&j], |r| Ok((r.get(0)?, r.get(1)?)))?;
        if n < ids.len() as i64 || kinds != 1 { return Ok(None) }
        self.con.query_row("SELECT value FROM json_each(?) ORDER BY (SELECT count(*) FROM photo_tags WHERE photo_id=value) DESC, (SELECT turn=0 FROM photos WHERE id=value), value LIMIT 1", [&j], |r| r.get(0)).optional()
    }
}

// ---- groups for the window ----
#[derive(Serialize, Clone, PartialEq, Debug)]
pub struct Copy { pub id: i64, v: String, pub name: String, pub path: String, pub place: String, tags: Vec<String>, pub drop: bool, pub away: bool, /** name of the cloud it is in */ pub cloud: Option<String>, /** a live photo, its short video goes with it */ pub live: bool }
#[derive(Serialize, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Kind { /** something to clean */ Clean, /** only copies on other disks and in a cloud */ Backup, /** the user wants them all */ Left }
#[derive(Serialize, Clone, PartialEq, Debug)]
pub struct Group { key: String, pub kind: Kind, pub video: bool, pub size: i64, sort: i64, pub copies: Vec<Copy> }
/// `turn` changes with every change of the groups, so the window knows when to ask for them again.
#[derive(Serialize, Debug)]
pub struct Counts { pub photos: usize, pub groups: usize, turn: u64, busy: bool }
#[derive(Serialize)]
pub struct Cleaning { done: usize, all: usize }

type Seen = HashMap<i64, (String, i64, i64, FileId)>;
pub struct Copies {
    db: Mutex<Db>, seen: Mutex<Seen>, now: Mutex<Arc<Vec<Group>>>, turn: AtomicU64, busy: AtomicBool,
    deleting: Mutex<()>, stop: AtomicBool, progress: Mutex<(usize, usize)>,
}
impl Copies {
    pub fn new(db: Db) -> Self {
        Self { db: Mutex::new(db), seen: Default::default(), now: Default::default(), turn: AtomicU64::new(1), busy: AtomicBool::new(false), deleting: Default::default(), stop: AtomicBool::new(false), progress: Default::default() }
    }
    fn db(&self) -> MutexGuard<'_, Db> { self.db.lock().unwrap_or_else(|e| e.into_inner()) }
    /// Two deletions at once could each rely on the copy the other one is deleting.
    pub fn deleting(&self) -> MutexGuard<'_, ()> { self.deleting.lock().unwrap_or_else(|e| e.into_inner()) }
    pub fn groups(&self) -> Arc<Vec<Group>> { self.now.lock().unwrap().clone() }
    pub fn group_of(&self, id: i64) -> Option<Group> { self.groups().iter().find(|g| g.copies.iter().any(|c| c.id == id)).cloned() }
    pub fn counts(&self) -> Counts {
        let g = self.groups();
        Counts { photos: g.iter().filter(|g| g.kind == Kind::Clean).count(), groups: g.len(), turn: self.turn.load(Relaxed), busy: self.busy.load(Relaxed) }
    }
    pub fn progress(&self) -> Cleaning { let (done, all) = *self.progress.lock().unwrap(); Cleaning { done, all } }
    pub fn stop(&self) { self.stop.store(true, Relaxed) }
}

// ---- cleaning ----
/// One group: ids to delete, and ids that stay.
#[derive(Deserialize, Default, Clone)]
#[serde(default)]
pub struct Plan { pub keep: Vec<i64>, pub drop: Vec<i64> }
#[derive(Serialize, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Why { /** no copy that would stay */ Alone, /** the content is no longer the same */ Changed, /** two paths to one file */ Same, /** only in the cloud */ Cloud, /** gone or unreadable */ Unreadable, /** the user stopped it */ Stopped }
/// `left` are still on disk although we tried, `lost` are photos whose kept copy vanished together with the deleted one.
#[derive(Serialize, Default, Debug)]
pub struct Cleaned { pub removed: Vec<i64>, pub left: Vec<i64>, pub skipped: Vec<(i64, Why)>, pub lost: Vec<String>, pub bytes: i64 }
struct Pair { drop: i64, path: PathBuf, look: Look, keep: i64, keep_path: PathBuf, keep_look: Look }
impl Pair { fn holds(&self) -> bool { look(&self.path) == Some(self.look) && look(&self.keep_path) == Some(self.keep_look) } }

impl Library {
    pub(crate) fn copies_loop(self: Arc<Self>) {
        step_aside();
        let (mut rev, mut tried) = (0, HashSet::new());
        loop {
            std::thread::sleep(Duration::from_secs(1));
            if self.is_closed() { return }
            if self.rev() == rev || self.progress().scanning { continue }
            rev = self.rev();
            loop {
                let more = self.hash_some(Duration::from_secs(2), &mut tried).unwrap_or_else(|e| { eprintln!("Looking for duplicates failed: {e}"); false });
                let was = self.copies.busy.swap(more, Relaxed);
                if self.regroup().unwrap_or(false) || was != more { self.touch() }
                if !more { break }
                if self.is_closed() { return }
                if self.progress().scanning { rev = 0; break }
            }
        }
    }
    /// Does everything at once, without waiting for the background.
    pub fn find_copies(&self) -> Result<()> {
        let mut tried = HashSet::new();
        while !self.is_closed() && self.hash_some(Duration::from_secs(60), &mut tried)? {}
        self.regroup().map(|_| ())
    }
    /// Reads files for about the given time; returns whether there is more to do.
    fn hash_some(&self, time: Duration, tried: &mut HashSet<(i64, i64, i64)>) -> Result<bool> {
        let start = Instant::now();
        // Rest after each file, one thread only: scrolling through photos matters more.
        let read = |j: &Job, limit| { let t = Instant::now(); let h = hash(Path::new(&j.path), j.size, j.mtime, limit); std::thread::sleep(t.elapsed() / 5); h };
        let over = || start.elapsed() > time || self.is_closed();
        let mut jobs = self.copies.db().without_head()?;
        jobs.retain(|j| !tried.contains(&(j.id, j.size, j.mtime)));
        if !jobs.is_empty() {
            let mut done = vec![];
            for j in jobs {
                if over() { break }
                match read(&j, HEAD) { Some(h) => done.push((j, h)), None => { tried.insert((j.id, j.size, j.mtime)); } }
            }
            for part in done.chunks(500) { self.db().set_heads(part)? }
            return Ok(true);
        }
        let mut jobs = self.copies.db().without_full()?;
        jobs.retain(|j| !tried.contains(&(j.id, j.size, j.mtime)));
        for j in jobs {
            if over() { return Ok(true) }
            let whole = if j.size > LARGE { sampled(Path::new(&j.path), j.size, j.mtime) } else { read(&j, u64::MAX) };
            match whole { Some(h) => self.db().set_full(&j, &h)?, None => { tried.insert((j.id, j.size, j.mtime)); } }
        }
        Ok(false)
    }
    /// Puts the groups together again from what is already known; returns whether anything changed.
    pub fn regroup(&self) -> Result<bool> {
        // Held to the end, so an older result cannot replace a newer one.
        let mut seen = self.copies.seen.lock().unwrap_or_else(|e| e.into_inner());
        let (rows, tags, live) = {
            let db = self.copies.db();
            let rows = db.copies()?;
            let tags = db.tag_names(&rows.iter().map(|r| r.id).collect::<Vec<_>>())?;
            let mut live = HashSet::new();
            for r in &rows { if db.moving(r.id)?.is_some() { live.insert(r.id); } }
            (rows, tags, live)
        };
        let mut next = Seen::new();
        for r in &rows {
            let file = match seen.remove(&r.id) {
                Some(s) if s.0 == r.path && s.1 == r.size && s.2 == r.mtime => Some(s.3),
                _ => look(Path::new(&r.path)).map(|l| l.file),
            };
            if let Some(f) = file { next.insert(r.id, (r.path.clone(), r.size, r.mtime, f)); }
        }
        *seen = next;
        let mut groups: Vec<Group> = rows.chunk_by(|a, b| a.full == b.full).filter_map(|rows| self.group(rows, &tags, &live, &seen)).collect();
        groups.sort_by(|a, b| b.sort.cmp(&a.sort).then_with(|| a.key.cmp(&b.key)));
        let mut now = self.copies.now.lock().unwrap();
        if **now == groups { return Ok(false) }
        *now = Arc::new(groups);
        self.copies.turn.fetch_add(1, Relaxed);
        Ok(true)
    }
    fn group(&self, rows: &[Row], tags: &HashMap<i64, Vec<String>>, live: &HashSet<i64>, seen: &Seen) -> Option<Group> {
        let rows: Vec<&Row> = rows.iter().filter(|r| seen.contains_key(&r.id)).collect();
        let id = |r: &Row| seen[&r.id].3;
        let list: Vec<Candidate> = rows.iter().map(|r| Candidate {
            path: &r.path, tagged: tags.contains_key(&r.id), mtime: r.mtime, disk: id(r).disk, home: !self.rules.home.is_empty() && self.rules.under(&self.rules.home, &r.path), kept: r.kept,
        }).collect();
        let (mut files, mut copies, mut left) = (HashSet::new(), vec![], true);
        for Choice { index: i, drop, away } in suggest(&self.rules, &list) {
            let r = rows[i];
            if !files.insert(id(r)) { continue } // another path to a file that is already here
            left &= r.kept;
            copies.push(Copy { id: r.id, v: turned_version(r.size, r.mtime, r.turn), name: r.name.clone(), path: r.path.clone(), place: place(&self.rules, &r.path), tags: tags.get(&r.id).cloned().unwrap_or_default(), drop, away, cloud: self.rules.parent(&r.path).and_then(|d| self.rules.cloud(d)).map(|c| c.name), live: live.contains(&r.id) });
        }
        if copies.len() < 2 { return None }
        let kind = if copies.iter().any(|c| c.drop) { Kind::Clean } else if left { Kind::Left } else { Kind::Backup };
        Some(Group { key: rows[0].full.iter().map(|b| format!("{b:02x}")).collect(), kind, video: self.rules.is_video(&rows[0].path), size: rows[0].size, sort: rows.iter().map(|r| r.sort).min()?, copies })
    }
    /// “Leave them all” for the given copies, or offer them again (no ids = all).
    pub fn leave_copies(&self, ids: &[i64], leave: bool) -> Result<()> {
        if leave { self.db().leave(ids)? } else { self.db().offer(ids)? }
        self.regroup()?;
        self.touch();
        Ok(())
    }

    /// The short videos of live photos that go away in `plans`, each to be compared with the video of the photo that stays.
    fn moving_parts(&self, plans: &[Plan]) -> Result<Vec<(i64, Plan)>> {
        let db = self.files();
        let every: Vec<i64> = plans.iter().flat_map(|p| p.drop.iter().copied()).collect();
        // Without videos shared with another photo that stays.
        let going: HashSet<i64> = db.live(&every)?.into_iter().collect();
        let mut out = vec![];
        for plan in plans {
            let keep = plan.keep.iter().filter_map(|k| db.moving(*k).transpose()).collect::<Result<Vec<_>>>()?;
            for id in &plan.drop { if let Some(video) = db.moving(*id)?.filter(|v| going.contains(v)) { out.push((*id, Plan { keep: keep.clone(), drop: vec![video] })) } }
        }
        Ok(out)
    }

    /// Deletes copies using `how`. Whatever the plan says, a file goes only if another one with the same content stays.
    pub fn clean(&self, plans: &[Plan], how: impl Fn(&[PathBuf])) -> Result<Cleaned> {
        let _alone = self.copies.deleting();
        self.copies.stop.store(false, Relaxed);
        *self.copies.progress.lock().unwrap() = (0, plans.iter().map(|p| p.drop.len()).sum());
        let moving = self.moving_parts(plans)?; // while the photos are still there
        let mut out = Cleaned::default();
        let (mut stay, mut go, mut asked) = (HashSet::new(), HashSet::new(), HashSet::new());
        let (mut batch, mut since) = (vec![], Instant::now());
        for plan in plans {
            for id in &plan.drop {
                self.copies.progress.lock().unwrap().0 += 1;
                if !asked.insert(*id) { continue }
                if self.copies.stop.load(Relaxed) || !out.lost.is_empty() { out.skipped.push((*id, Why::Stopped)); continue }
                match self.check(*id, plan, &stay, &go) {
                    Ok(p) => {
                        stay.insert(p.keep_look.file);
                        go.insert(p.look.file);
                        let away = p.look.file.disk != p.keep_look.file.disk;
                        if batch.is_empty() { since = Instant::now() }
                        batch.push(p);
                        // Between disks one by one, in case they are one disk after all.
                        if away || batch.len() >= BATCH || since.elapsed() > Duration::from_secs(2) { self.delete(std::mem::take(&mut batch), &mut out, &how)? }
                    }
                    Err(why) => out.skipped.push((*id, why)),
                }
            }
        }
        self.delete(batch, &mut out, &how)?;
        // The videos follow their photos under the same rule. One that has no equal stays, and then shows up as a video of its own.
        let mut extra = Cleaned::default();
        for (photo, plan) in moving {
            if !out.removed.contains(&photo) || self.copies.stop.load(Relaxed) || !asked.insert(plan.drop[0]) { continue }
            if let Ok(p) = self.check(plan.drop[0], &plan, &stay, &go) {
                stay.insert(p.keep_look.file);
                go.insert(p.look.file);
                self.delete(vec![p], &mut extra, &how)?;
            }
        }
        out.bytes += extra.bytes;
        out.lost.extend(extra.lost);
        self.regroup()?;
        self.touch();
        Ok(out)
    }
    /// Finds a copy that stays and reads both files. `stay` and `go` are files other pairs already rely on or delete.
    fn check(&self, id: i64, plan: &Plan, stay: &HashSet<FileId>, go: &HashSet<FileId>) -> std::result::Result<Pair, Why> {
        let file = |id: i64| { let p = PathBuf::from(self.files().file(id)?.path); look(&p).map(|l| (p, l)) };
        let (path, look) = file(id).ok_or(Why::Unreadable)?;
        if look.offline { return Err(Why::Cloud) }
        if stay.contains(&look.file) { return Err(Why::Same) }
        let mut keep: Vec<_> = plan.keep.iter().filter(|k| **k != id && !plan.drop.contains(k)).filter_map(|k| file(*k).map(|(p, l)| (*k, p, l))).collect();
        keep.sort_by_key(|k| k.2.file.disk != look.file.disk); // tags should stay on the disk they are on
        let mut why = Why::Alone;
        for (keep, keep_path, keep_look) in keep {
            if keep_look.offline || go.contains(&keep_look.file) { continue }
            let one = keep_look.file == look.file || std::fs::canonicalize(&path).ok().zip(std::fs::canonicalize(&keep_path).ok()).is_none_or(|(a, b)| a == b);
            if one || keep_look.file.disk != look.file.disk && same_folder(&path, &keep_path) != Some(false) { why = Why::Same; continue }
            match keep_look.size == look.size && same_content(&path, &keep_path, &self.copies.stop).map_err(|_| if self.copies.stop.load(Relaxed) { Why::Stopped } else { Why::Unreadable })? {
                true => return Ok(Pair { drop: id, path, look, keep, keep_path, keep_look }),
                false => why = Why::Changed,
            }
        }
        Err(why)
    }
    fn delete(&self, mut batch: Vec<Pair>, out: &mut Cleaned, how: impl Fn(&[PathBuf])) -> Result<()> {
        batch.retain(|p| { let ok = p.holds(); if !ok { out.skipped.push((p.drop, Why::Changed)) } ok });
        if batch.is_empty() { return Ok(()) }
        // Tags first: if anything fails later, the worst case is a tag on both copies of the same photo.
        self.db().copy_tags(&batch.iter().map(|p| (p.drop, p.keep)).collect::<Vec<_>>())?;
        let left = self.remove_files(batch.iter().map(|p| (p.drop, p.path.clone())).collect(), how)?;
        for p in &batch {
            if left.contains(&p.drop) { out.left.push(p.drop); continue }
            out.removed.push(p.drop);
            out.bytes += p.look.size;
            if look(&p.keep_path).is_none_or(|l| l.file != p.keep_look.file) { out.lost.push(p.keep_path.to_string_lossy().into()) }
        }
        Ok(())
    }
}
