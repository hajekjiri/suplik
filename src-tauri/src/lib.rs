pub mod api;
pub mod db;
pub mod disks;
pub mod duplicates;
pub mod hevc;
pub mod library;
#[cfg(target_os = "linux")]
pub mod linux;
pub mod meta;
pub mod places;
pub mod raw;
pub mod rules;
pub mod streets;
pub mod thumbs;
pub mod turn;
pub mod update;
pub mod video;
#[cfg(all(windows, target_env = "gnu"))]
pub mod webview_loader;

use std::path::Path;
use std::sync::Arc;

pub fn open(data: &Path, home: &str) -> Result<Arc<library::Library>, Box<dyn std::error::Error>> {
    std::fs::create_dir_all(data)?;
    // Folder names used up to 0.3.0
    for (old, new) in [("nahledy", "thumbs"), ("zalohy", "backups")] { let _ = std::fs::rename(data.join(old), data.join(new)); }
    let rules = rules::Rules::new(rules::this_os(), home);
    let file = data.join("suplik.db");
    let db = db::Db::open(&file, rules.clone())?;
    backup(&db, &data.join("backups"));
    Ok(library::Library::new(db, db::Db::reader(&file, rules.clone())?, db::Db::reader(&file, rules.clone())?, db::Db::reader(&file, rules.clone())?, rules))
}
/// Tags are the only thing that cannot be read from disk again, hence a daily backup; the last five are kept.
fn backup(db: &db::Db, dir: &Path) {
    let day = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() / 86400);
    let file = dir.join(format!("suplik-{day}.db"));
    if file.exists() || std::fs::create_dir_all(dir).is_err() { return }
    if let Err(e) = db.backup(&file) { eprintln!("Backup failed: {e}"); let _ = std::fs::remove_file(&file); return }
    let mut old: Vec<_> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).collect();
    old.sort();
    for f in old.iter().rev().skip(5) { let _ = std::fs::remove_file(f); }
}
