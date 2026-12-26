//! Database: cache of found photos, and tags. The photos themselves are never written to.
use crate::meta::{self, Meta};
use crate::rules::{Rules, fold, nfc};
use rusqlite::{Connection, OptionalExtension, Result, Row, TransactionBehavior, params, params_from_iter, types::Value as Sql};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::collections::HashMap;
use std::path::Path;

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS photos(
  id INTEGER PRIMARY KEY, path TEXT NOT NULL, key TEXT NOT NULL UNIQUE, name TEXT NOT NULL, search TEXT NOT NULL,
  size INTEGER NOT NULL, mtime INTEGER NOT NULL, offline INTEGER NOT NULL, missing INTEGER NOT NULL DEFAULT 0,
  taken INTEGER, place TEXT NOT NULL DEFAULT '', sort INTEGER NOT NULL, thumb_v TEXT NOT NULL DEFAULT '');
CREATE INDEX IF NOT EXISTS photos_sort ON photos(missing, sort DESC, id);
CREATE INDEX IF NOT EXISTS photos_move ON photos(size, mtime);
CREATE TABLE IF NOT EXISTS suggestions(
  photo_id INTEGER NOT NULL REFERENCES photos(id) ON DELETE CASCADE, kind INTEGER NOT NULL,
  name TEXT NOT NULL, key TEXT NOT NULL, PRIMARY KEY(photo_id, kind)) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS suggestions_key ON suggestions(key);
CREATE TABLE IF NOT EXISTS tags(id INTEGER PRIMARY KEY, name TEXT NOT NULL, key TEXT NOT NULL UNIQUE, used INTEGER NOT NULL DEFAULT 0);
CREATE TABLE IF NOT EXISTS photo_tags(
  photo_id INTEGER NOT NULL REFERENCES photos(id) ON DELETE CASCADE,
  tag_id INTEGER NOT NULL REFERENCES tags(id) ON DELETE CASCADE, PRIMARY KEY(photo_id, tag_id)) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS photo_tags_tag ON photo_tags(tag_id);
CREATE TABLE IF NOT EXISTS dismissed(
  photo_id INTEGER NOT NULL REFERENCES photos(id) ON DELETE CASCADE, key TEXT NOT NULL, PRIMARY KEY(photo_id, key)) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS settings(key TEXT PRIMARY KEY, value TEXT NOT NULL);
";
/// Added after 1.0.0. `gps` says the position was already looked for, so photos without one are not read again and again.
const POSITION: &str = "ALTER TABLE photos ADD COLUMN lat REAL; ALTER TABLE photos ADD COLUMN lon REAL; ALTER TABLE photos ADD COLUMN gps INTEGER NOT NULL DEFAULT 0;";
/// Also after 1.0.0: quarters clockwise by which the user turned the photo. Like tags it belongs to the photo, not to the file.
const TURN: &str = "ALTER TABLE photos ADD COLUMN turn INTEGER NOT NULL DEFAULT 0;";
/// A suggestion the user has neither accepted nor dismissed yet.
const OPEN: &str = "NOT EXISTS(SELECT 1 FROM photo_tags x JOIN tags t ON t.id=x.tag_id WHERE x.photo_id=s.photo_id AND t.key=s.key)
  AND NOT EXISTS(SELECT 1 FROM dismissed d WHERE d.photo_id=s.photo_id AND d.key=s.key)";

pub struct Rec { pub path: String, pub size: i64, pub mtime: i64, pub offline: bool, pub meta: Option<Meta> }
#[derive(Clone)]
pub struct Known { pub id: i64, pub path: String, pub size: i64, pub mtime: i64, pub offline: bool, pub missing: bool, pub gps: bool }
#[derive(Clone)]
pub struct FileRow { pub path: String, pub v: String, pub offline: bool, pub thumb_v: String }

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Filter {
    pub tags: Vec<i64>, pub suggestion: String, pub untagged: bool, pub text: String,
    /// Boxes [west, south, east, north] on the map; the photo lies in at least one. West greater than east crosses the 180° meridian.
    pub area: Vec<[f64; 4]>,
}
/// Photos with a position, newest first: id, latitude, longitude and index into `places`.
#[derive(Serialize)]
pub struct Map { places: Vec<String>, photos: Vec<(i64, f64, f64, usize)> }
#[derive(Serialize)]
pub struct Named { pub id: i64, pub name: String, pub n: i64 }
#[derive(Serialize)]
pub struct Suggestion { pub kind: i64, pub key: String, pub name: String, pub n: i64 }
#[derive(Serialize)]
pub struct Detail { id: i64, name: String, path: String, size: i64, taken: Option<i64>, sort: i64, place: String, offline: bool, v: String, tags: Vec<Named>, suggestions: Vec<Suggestion> }
#[derive(Serialize)]
pub struct Summary { tags: Vec<Named>, suggestions: Vec<Suggestion> }
#[derive(Serialize)]
pub struct Overview { total: i64, untagged: i64, tags: Vec<Named>, recent: Vec<Named>, suggestions: Vec<Suggestion> }
#[derive(Serialize, Debug, PartialEq)]
pub struct Done { pub n: usize, pub name: String }

enum Undo { Tagged(i64, Vec<i64>), Untagged(i64, Vec<i64>), Dismissed(String, Vec<i64>), Turned(i64, i64) }

pub struct Db { pub(crate) con: Connection, rules: Rules, undo: Vec<Undo> }

fn ids_json(ids: &[i64]) -> String { serde_json::to_string(ids).unwrap() }
fn version(size: i64, mtime: i64) -> String { format!("{mtime:x}-{size:x}") }
/// Version for the window; the third part says how the photo is turned.
pub(crate) fn turned_version(size: i64, mtime: i64, turn: i64) -> String {
    let v = version(size, mtime);
    if turn == 0 { v } else { format!("{v}-{turn}") }
}
fn gone(p: &str) -> bool { std::fs::symlink_metadata(p).is_err_and(|e| is_gone(&e)) }
pub fn is_gone(e: &std::io::Error) -> bool {
    matches!(e.kind(), std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory)
}
fn clean(name: &str) -> String {
    nfc(name).split_whitespace().collect::<Vec<_>>().join(" ").chars().take(80).collect()
}
fn known(r: &Row) -> Result<Known> {
    Ok(Known { id: r.get(0)?, path: r.get(1)?, size: r.get(2)?, mtime: r.get(3)?, offline: r.get(4)?, missing: r.get(5)?, gps: r.get(6)? })
}
const KNOWN: &str = "id,path,size,mtime,offline,missing,gps";

impl Db {
    pub fn open(file: &Path, rules: Rules) -> Result<Self> {
        let mut con = Connection::open(file)?;
        con.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL; PRAGMA foreign_keys=ON;")?;
        con.execute_batch(SCHEMA)?;
        con.execute_batch(crate::duplicates::SCHEMA)?;
        let tx = con.transaction_with_behavior(TransactionBehavior::Immediate)?;
        for (column, add) in [("gps", POSITION), ("turn", TURN)] {
            if !tx.prepare("SELECT 1 FROM pragma_table_info('photos') WHERE name=?")?.exists([column])? { tx.execute_batch(add)? }
        }
        tx.commit()?;
        con.set_prepared_statement_cache_capacity(64);
        Ok(Self { con, rules, undo: vec![] })
    }
    /// Another read-only connection: in WAL mode it does not wait for a write in progress.
    pub fn reader(file: &Path, rules: Rules) -> Result<Self> {
        let con = Connection::open(file)?;
        con.execute_batch("PRAGMA query_only=ON;")?;
        con.set_prepared_statement_cache_capacity(64);
        Ok(Self { con, rules, undo: vec![] })
    }
    pub fn get<T: DeserializeOwned>(&self, key: &str) -> Option<T> {
        let s: String = self.con.query_row("SELECT value FROM settings WHERE key=?", [key], |r| r.get(0)).ok()?;
        serde_json::from_str(&s).ok()
    }
    pub fn set<T: Serialize>(&self, key: &str, value: &T) -> Result<()> {
        self.con.execute("INSERT OR REPLACE INTO settings VALUES(?,?)", params![key, serde_json::to_string(value).unwrap()])?;
        Ok(())
    }
    pub fn backup(&self, file: &Path) -> Result<()> {
        self.con.execute("VACUUM INTO ?", [file.to_string_lossy()])?;
        Ok(())
    }
    pub(crate) fn tx<T>(&mut self, f: impl FnOnce(&mut Self) -> Result<T>) -> Result<T> {
        self.con.execute_batch("BEGIN IMMEDIATE")?;
        let r = f(self);
        self.con.execute_batch(if r.is_ok() { "COMMIT" } else { "ROLLBACK" })?;
        r
    }

    // ---- file cache ----
    pub fn known(&self) -> Result<HashMap<String, Known>> {
        let mut st = self.con.prepare(&format!("SELECT {KNOWN},key FROM photos"))?;
        st.query_map([], |r| Ok((r.get(7)?, known(r)?)))?.collect()
    }
    pub fn apply(&mut self, recs: &[Rec]) -> Result<Vec<i64>> {
        self.tx(|db| recs.iter().map(|r| db.apply_one(r)).collect())
    }
    /// A moved or renamed file keeps its id, and with it its tags.
    fn apply_one(&self, f: &Rec) -> Result<i64> {
        let key = self.rules.key(&f.path);
        let mut row = self.con.prepare_cached(&format!("SELECT {KNOWN} FROM photos WHERE key=?"))?.query_row([&key], known).optional()?;
        let same = row.as_ref().is_some_and(|r| r.size == f.size && r.mtime == f.mtime);
        if !same && let Some(moved) = self.find_moved(f, row.as_ref().map_or(-1, |r| r.id))? {
            // A different photo used to be at the target path: free the path, but keep its tags recoverable.
            if let Some(old) = &row {
                self.con.execute("UPDATE photos SET key=?, missing=1 WHERE id=?", params![format!("{key}\0{}", old.id), old.id])?;
            }
            row = Some(moved);
        }
        // Cloud-only files are not read and others may be locked; if unchanged, what we learned earlier still holds.
        let (meta, gps) = match (&f.meta, &row) {
            (Some(m), _) => (m.clone(), true),
            (None, Some(r)) if r.size == f.size && r.mtime == f.mtime =>
                self.con.query_row("SELECT taken, place, lat, lon FROM photos WHERE id=?", [r.id], |x| Ok((Meta { taken: x.get(0)?, place: x.get(1)?, at: x.get::<_, Option<f64>>(2)?.zip(x.get(3)?) }, r.gps)))?,
            _ => (Meta::default(), false),
        };
        let name = nfc(self.rules.name(&f.path));
        let month = meta.taken.map(meta::month_label).unwrap_or_default();
        let search = fold(&format!("{} {} {}", f.path, meta.place, month));
        let sort = meta.taken.unwrap_or(f.mtime.div_euclid(1_000_000_000));
        let p = params![f.path, key, name, search, f.size, f.mtime, f.offline, meta.taken, meta.place, sort, row.as_ref().map(|r| r.id), meta.at.map(|a| a.0), meta.at.map(|a| a.1), gps];
        let id = match &row {
            Some(r) => {
                self.con.prepare_cached("UPDATE photos SET path=?1,key=?2,name=?3,search=?4,size=?5,mtime=?6,offline=?7,taken=?8,place=?9,sort=?10,lat=?12,lon=?13,gps=?14,missing=0 WHERE id=?11")?.execute(p)?;
                r.id
            }
            None => {
                self.con.prepare_cached("INSERT INTO photos(path,key,name,search,size,mtime,offline,taken,place,sort,id,lat,lon,gps) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14)")?.execute(p)?;
                self.con.last_insert_rowid()
            }
        };
        self.con.prepare_cached("DELETE FROM suggestions WHERE photo_id=?")?.execute([id])?;
        for (kind, name) in [self.rules.suggest(&f.path), meta.place, month].iter().enumerate() {
            let k = fold(name);
            if !k.is_empty() {
                self.con.prepare_cached("INSERT INTO suggestions VALUES(?,?,?,?)")?.execute(params![id, kind as i64, name, k])?;
            }
        }
        Ok(id)
    }
    fn find_moved(&self, f: &Rec, except: i64) -> Result<Option<Known>> {
        let mut st = self.con.prepare_cached(&format!("SELECT {KNOWN} FROM photos WHERE size=? AND mtime=? AND id<>?"))?;
        let mut c: Vec<Known> = st.query_map(params![f.size, f.mtime, except], known)?.collect::<Result<_>>()?;
        c.retain(|r| gone(&r.path));
        // What has just vanished goes before a copy that has been in the trash for a while.
        if c.iter().any(|r| !r.missing) { c.retain(|r| !r.missing) }
        if c.len() > 1 {
            let name = self.rules.key(self.rules.name(&f.path));
            c.retain(|r| self.rules.key(self.rules.name(&r.path)) == name);
        }
        if c.len() > 1 && let Some(id) = self.richest_copy(&c.iter().map(|r| r.id).collect::<Vec<_>>())? { c.retain(|r| r.id == id) }
        Ok(if c.len() == 1 { c.pop() } else { None })
    }
    pub fn present(&self) -> Result<Vec<(i64, String)>> {
        self.con.prepare("SELECT id, path FROM photos WHERE missing=0")?.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect()
    }
    pub fn mark_missing(&self, ids: &[i64]) -> Result<()> {
        if !ids.is_empty() { self.con.execute("UPDATE photos SET missing=1 WHERE id IN (SELECT value FROM json_each(?))", [ids_json(ids)])?; }
        Ok(())
    }
    pub fn file(&self, id: i64) -> Option<FileRow> {
        self.con.prepare_cached("SELECT path,size,mtime,offline,thumb_v FROM photos WHERE id=? AND missing=0").ok()?
            .query_row([id], |r| Ok(FileRow { path: r.get(0)?, v: version(r.get(1)?, r.get(2)?), offline: r.get(3)?, thumb_v: r.get(4)? })).ok()
    }
    pub fn set_thumb(&self, id: i64, v: &str) -> Result<()> {
        self.con.prepare_cached("UPDATE photos SET thumb_v=? WHERE id=?")?.execute(params![v, id])?;
        Ok(())
    }

    /// Newest photos that still have no thumbnail.
    pub fn without_thumb(&self, among: i64) -> Result<Vec<i64>> {
        self.con.prepare_cached("SELECT id FROM (SELECT id,thumb_v,offline FROM photos WHERE missing=0 ORDER BY sort DESC, id LIMIT ?) WHERE thumb_v='' AND offline=0")?
            .query_map([among], |r| r.get(0))?.collect()
    }

    // ---- reading ----
    /// Condition and order for the photos that match the filter, newest first.
    fn matching(f: &Filter) -> (String, Vec<Sql>) {
        let mut sql = "p.missing=0".to_string();
        let mut args: Vec<Sql> = vec![];
        for t in &f.tags {
            sql += " AND EXISTS(SELECT 1 FROM photo_tags x WHERE x.photo_id=p.id AND x.tag_id=?)";
            args.push((*t).into());
        }
        if !f.suggestion.is_empty() {
            sql += &format!(" AND EXISTS(SELECT 1 FROM suggestions s WHERE s.photo_id=p.id AND s.key=? AND {OPEN})");
            args.push(f.suggestion.clone().into());
        }
        if f.untagged { sql += " AND NOT EXISTS(SELECT 1 FROM photo_tags x WHERE x.photo_id=p.id)" }
        for w in fold(&f.text).split_whitespace() {
            sql += " AND (instr(p.search,?)>0 OR EXISTS(SELECT 1 FROM photo_tags x JOIN tags t ON t.id=x.tag_id WHERE x.photo_id=p.id AND instr(t.key,?)>0))";
            args.extend([w.to_string().into(), w.to_string().into()]);
        }
        if !f.area.is_empty() {
            let boxes = f.area.iter().map(|&[w, s, e, n]| {
                args.extend([s, n, w, e].map(Sql::from));
                format!("p.lat>=? AND p.lat<? AND (p.lon>=? {} p.lon<?)", if w <= e { "AND" } else { "OR" })
            }).collect::<Vec<_>>();
            sql += &format!(" AND ({})", boxes.join(" OR "));
        }
        (sql + " ORDER BY p.sort DESC, p.id", args)
    }
    /// Photo ids, each with its year and month for the headings.
    pub fn list(&self, f: &Filter) -> Result<Vec<(i64, i64)>> {
        let (matching, args) = Self::matching(f);
        self.con.prepare(&format!("SELECT p.id, p.sort FROM photos p WHERE {matching}"))?.query_map(params_from_iter(args), |r| Ok((r.get(0)?, meta::year_month(r.get(1)?))))?.collect()
    }
    pub fn map(&self, f: &Filter) -> Result<Map> {
        let (matching, args) = Self::matching(f);
        let mut st = self.con.prepare(&format!("SELECT p.id, p.lat, p.lon, p.place FROM photos p WHERE p.lat IS NOT NULL AND {matching}"))?;
        let (mut index, mut rows) = (HashMap::new(), st.query(params_from_iter(args))?);
        let mut map = Map { places: vec![], photos: vec![] };
        while let Some(r) = rows.next()? {
            let place: String = r.get(3)?;
            let at = *index.entry(place).or_insert_with_key(|p| { map.places.push(p.clone()); map.places.len() - 1 });
            map.photos.push((r.get(0)?, r.get(1)?, r.get(2)?, at));
        }
        Ok(map)
    }
    pub fn details(&self, ids: &[i64]) -> Result<Vec<Detail>> {
        ids.iter().filter_map(|id| self.detail(*id).optional().transpose()).collect()
    }
    fn detail(&self, id: i64) -> Result<Detail> {
        let mut d = self.con.prepare_cached("SELECT name,path,size,mtime,taken,sort,place,offline,turn FROM photos WHERE id=?")?.query_row([id], |r| Ok(Detail {
            id, name: r.get(0)?, path: r.get(1)?, size: r.get(2)?, v: turned_version(r.get(2)?, r.get(3)?, r.get(8)?), taken: r.get(4)?, sort: r.get(5)?, place: r.get(6)?, offline: r.get(7)?, tags: vec![], suggestions: vec![],
        }))?;
        d.tags = self.con.prepare_cached("SELECT t.id,t.name FROM photo_tags x JOIN tags t ON t.id=x.tag_id WHERE x.photo_id=? ORDER BY t.key")?
            .query_map([id], |r| Ok(Named { id: r.get(0)?, name: r.get(1)?, n: 1 }))?.collect::<Result<_>>()?;
        d.suggestions = self.con.prepare_cached(&format!("SELECT min(s.kind),s.key,s.name,1 FROM suggestions s WHERE s.photo_id=? AND {OPEN} GROUP BY s.key ORDER BY 1"))?
            .query_map([id], suggestion)?.collect::<Result<_>>()?;
        Ok(d)
    }
    pub fn summary(&self, ids: &[i64]) -> Result<Summary> {
        let j = ids_json(ids);
        Ok(Summary {
            tags: self.con.prepare_cached("SELECT t.id,t.name,count(*) FROM photo_tags x JOIN tags t ON t.id=x.tag_id WHERE x.photo_id IN (SELECT value FROM json_each(?)) GROUP BY t.id ORDER BY 3 DESC, t.key")?
                .query_map([&j], named)?.collect::<Result<_>>()?,
            suggestions: self.con.prepare_cached(&format!("SELECT min(s.kind),s.key,min(s.name),count(DISTINCT s.photo_id) FROM suggestions s WHERE s.photo_id IN (SELECT value FROM json_each(?)) AND {OPEN} GROUP BY s.key ORDER BY 4 DESC, 1 LIMIT 12"))?
                .query_map([&j], suggestion)?.collect::<Result<_>>()?,
        })
    }
    pub fn overview(&self) -> Result<Overview> {
        let count = |sql: &str| self.con.prepare_cached(sql)?.query_row([], |r| r.get(0));
        Ok(Overview {
            total: count("SELECT count(*) FROM photos WHERE missing=0")?,
            untagged: count("SELECT count(*) FROM photos p WHERE missing=0 AND NOT EXISTS(SELECT 1 FROM photo_tags x WHERE x.photo_id=p.id)")?,
            tags: self.con.prepare_cached("SELECT t.id,t.name,count(p.id) FROM tags t LEFT JOIN photo_tags x ON x.tag_id=t.id LEFT JOIN photos p ON p.id=x.photo_id AND p.missing=0 GROUP BY t.id ORDER BY t.key")?
                .query_map([], named)?.collect::<Result<_>>()?,
            recent: self.con.prepare_cached("SELECT id,name,0 FROM tags WHERE used>0 ORDER BY used DESC LIMIT 9")?.query_map([], named)?.collect::<Result<_>>()?,
            suggestions: self.con.prepare_cached(&format!("SELECT s.kind,s.key,min(s.name),count(*) FROM suggestions s JOIN photos p ON p.id=s.photo_id WHERE p.missing=0 AND {OPEN} GROUP BY s.kind,s.key ORDER BY 4 DESC, 2"))?
                .query_map([], suggestion)?.collect::<Result<_>>()?,
        })
    }

    // ---- tags ----
    fn remember(&mut self, u: Undo) {
        self.undo.push(u);
        if self.undo.len() > 50 { self.undo.remove(0); }
    }
    pub fn add_tag(&mut self, ids: &[i64], name: &str) -> Result<Done> {
        let (name, key) = (clean(name), fold(&clean(name)));
        if key.is_empty() { return Ok(Done { n: 0, name: String::new() }) }
        self.tx(|db| {
            db.con.execute("INSERT OR IGNORE INTO tags(name,key) VALUES(?,?)", [&name, &key])?;
            db.con.execute("UPDATE tags SET used=(SELECT max(used)+1 FROM tags) WHERE key=?", [&key])?;
            let (tag, name): (i64, String) = db.con.query_row("SELECT id,name FROM tags WHERE key=?", [&key], |r| Ok((r.get(0)?, r.get(1)?)))?;
            let mut done = vec![];
            for id in ids {
                if db.con.prepare_cached("INSERT OR IGNORE INTO photo_tags SELECT id,? FROM photos WHERE id=?")?.execute([tag, *id])? > 0 { done.push(*id) }
            }
            let n = done.len();
            if n > 0 { db.remember(Undo::Tagged(tag, done)) }
            Ok(Done { n, name })
        })
    }
    pub fn remove_tag(&mut self, ids: &[i64], tag: i64) -> Result<Done> {
        self.tx(|db| {
            let mut done = vec![];
            for id in ids {
                if db.con.prepare_cached("DELETE FROM photo_tags WHERE tag_id=? AND photo_id=?")?.execute([tag, *id])? > 0 { done.push(*id) }
            }
            let name = db.con.query_row("SELECT name FROM tags WHERE id=?", [tag], |r| r.get(0)).optional()?.unwrap_or_default();
            let n = done.len();
            if n > 0 { db.remember(Undo::Untagged(tag, done)) }
            Ok(Done { n, name })
        })
    }
    /// Before a copy is deleted, the one that stays takes over its tags and dismissed suggestions, and how it is turned unless it is turned itself; the deleted one keeps them too, in case it is restored.
    /// Undoing an older step could take a tag from the copy that stays or give it to the deleted one, so those steps are forgotten.
    pub fn copy_tags(&mut self, pairs: &[(i64, i64)]) -> Result<()> {
        self.undo.clear();
        self.tx(|db| pairs.iter().try_for_each(|(from, to)| {
            db.con.prepare_cached("INSERT OR IGNORE INTO photo_tags SELECT ?2,tag_id FROM photo_tags WHERE photo_id=?1")?.execute([from, to])?;
            db.con.prepare_cached("INSERT OR IGNORE INTO dismissed SELECT ?2,key FROM dismissed WHERE photo_id=?1")?.execute([from, to])?;
            db.con.prepare_cached("UPDATE photos SET turn=(SELECT turn FROM photos WHERE id=?1) WHERE id=?2 AND turn=0")?.execute([from, to]).map(|_| ())
        }))
    }
    /// Relative on purpose: fast clicks may arrive in any order and still add up.
    pub fn turn(&mut self, id: i64, by: i64) -> Result<Done> {
        let n = self.con.prepare_cached("UPDATE photos SET turn=(turn+?)&3 WHERE id=?")?.execute([by, id])?;
        if n > 0 { self.remember(Undo::Turned(id, by)) }
        Ok(Done { n, name: String::new() })
    }
    fn open_with(&self, ids: &[i64], key: &str) -> Result<Vec<(i64, String)>> {
        self.con.prepare_cached(&format!("SELECT s.photo_id,min(s.name) FROM suggestions s WHERE s.photo_id IN (SELECT value FROM json_each(?)) AND s.key=? AND {OPEN} GROUP BY s.photo_id"))?
            .query_map(params![ids_json(ids), key], |r| Ok((r.get(0)?, r.get(1)?)))?.collect()
    }
    pub fn accept(&mut self, ids: &[i64], key: &str) -> Result<Done> {
        let rows = self.open_with(ids, key)?;
        let name = rows.first().map(|r| r.1.clone()).unwrap_or_default();
        self.add_tag(&rows.iter().map(|r| r.0).collect::<Vec<_>>(), &name)
    }
    pub fn dismiss(&mut self, ids: &[i64], key: &str) -> Result<Done> {
        let rows = self.open_with(ids, key)?;
        self.tx(|db| {
            for (id, _) in &rows { db.con.execute("INSERT OR IGNORE INTO dismissed VALUES(?,?)", params![id, key])?; }
            let (n, name) = (rows.len(), rows.first().map(|r| r.1.clone()).unwrap_or_default());
            if n > 0 { db.remember(Undo::Dismissed(key.into(), rows.iter().map(|r| r.0).collect())) }
            Ok(Done { n, name })
        })
    }
    pub fn undo(&mut self) -> Result<Done> {
        let Some(op) = self.undo.pop() else { return Ok(Done { n: 0, name: String::new() }) };
        self.tx(|db| {
            let n = match &op { Undo::Tagged(_, v) | Undo::Untagged(_, v) | Undo::Dismissed(_, v) => v.len(), Undo::Turned(..) => 1 };
            match op {
                Undo::Tagged(t, ids) => for id in ids { db.con.prepare_cached("DELETE FROM photo_tags WHERE tag_id=? AND photo_id=?")?.execute([t, id])?; },
                Undo::Untagged(t, ids) => for id in ids { db.con.prepare_cached("INSERT OR IGNORE INTO photo_tags VALUES(?,?)")?.execute([id, t])?; },
                Undo::Dismissed(k, ids) => for id in ids { db.con.execute("DELETE FROM dismissed WHERE photo_id=? AND key=?", params![id, k])?; },
                Undo::Turned(id, by) => { db.con.prepare_cached("UPDATE photos SET turn=(turn-?)&3 WHERE id=?")?.execute([by, id])?; }
            }
            Ok(Done { n, name: String::new() })
        })
    }
    /// Renaming to an existing name merges both tags.
    pub fn rename_tag(&mut self, id: i64, name: &str) -> Result<()> {
        let (name, key) = (clean(name), fold(&clean(name)));
        if key.is_empty() { return Ok(()) }
        self.undo.clear();
        self.tx(|db| {
            let other: Option<i64> = db.con.query_row("SELECT id FROM tags WHERE key=? AND id<>?", params![key, id], |r| r.get(0)).optional()?;
            if let Some(o) = other {
                db.con.execute("INSERT OR IGNORE INTO photo_tags SELECT photo_id,? FROM photo_tags WHERE tag_id=?", [o, id])?;
                db.con.execute("DELETE FROM tags WHERE id=?", [id])?;
            } else {
                db.con.execute("UPDATE tags SET name=?,key=? WHERE id=?", params![name, key, id])?;
            }
            Ok(())
        })
    }
    pub fn delete_tag(&mut self, id: i64) -> Result<()> {
        self.undo.clear();
        self.con.execute("DELETE FROM tags WHERE id=?", [id])?;
        Ok(())
    }
}
fn named(r: &Row) -> Result<Named> { Ok(Named { id: r.get(0)?, name: r.get(1)?, n: r.get(2)? }) }
fn suggestion(r: &Row) -> Result<Suggestion> { Ok(Suggestion { kind: r.get(0)?, key: r.get(1)?, name: r.get(2)?, n: r.get(3)? }) }
