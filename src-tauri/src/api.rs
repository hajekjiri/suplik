//! The only way the window talks to the core. Shared by the app and the dev server.
use crate::db::Filter;
use crate::duplicates::Plan;
use crate::library::Library;
use crate::{places, update};
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::PathBuf;

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Args { ids: Vec<i64>, id: i64, name: String, key: String, path: String, filter: Filter, area: [f64; 4], n: i64, groups: Vec<Plan> }

pub fn call(lib: &Library, cmd: &str, args: Value) -> Result<Value, String> {
    let a: Args = serde_json::from_value(args).map_err(|e| e.to_string())?;
    let err = |e: rusqlite::Error| e.to_string();
    macro_rules! read { ($e:expr) => { serde_json::to_value($e.map_err(err)?).map_err(|e| e.to_string()) } }
    macro_rules! write { ($e:expr) => {{ let r = read!($e); lib.touch(); r }} }
    match cmd {
        "poll" => Ok(json!({ "rev": lib.rev(), "progress": lib.progress() })),
        "state" => {
            let overview = lib.ui().overview().map_err(err)?;
            Ok(json!({
                "overview": overview, "copies": lib.copies.counts(), "configured": lib.configured(), "whole": lib.whole(), "folders": lib.folders(), "excluded": lib.excluded(),
                "min_size": lib.min_size(), "onboarded": lib.ui().get::<bool>("onboarded").unwrap_or(false), "version": env!("CARGO_PKG_VERSION"), "mac": cfg!(target_os = "macos"),
            }))
        }
        "list" => read!(lib.ui().list(&a.filter)),
        "map" => read!(lib.ui().map(&a.filter)),
        "towns" => Ok(json!(places::towns(a.area, a.n.clamp(0, 500) as usize))),
        "details" => read!(lib.ui().details(&a.ids[..a.ids.len().min(500)])),
        "summary" => read!(lib.ui().summary(&a.ids)),
        "live" => read!(lib.ui().live(&a.ids)),
        "add_tag" => write!(lib.db().add_tag(&a.ids, &a.name)),
        "remove_tag" => write!(lib.db().remove_tag(&a.ids, a.id)),
        "accept" => write!(lib.db().accept(&a.ids, &a.key)),
        "dismiss" => write!(lib.db().dismiss(&a.ids, &a.key)),
        "turn" => write!(lib.db().turn(a.id, a.n)),
        "undo" => write!(lib.db().undo()),
        "rename_tag" => write!(lib.db().rename_tag(a.id, &a.name)),
        "delete_tag" => write!(lib.db().delete_tag(a.id)),
        "trash" => {
            let left = lib.remove(&a.ids, to_trash).map_err(err)?;
            Ok(json!({ "left": left }))
        }
        // Only for volumes without a trash, and only after a second confirmation.
        "delete_forever" => Ok(json!({ "left": lib.remove(&a.ids, forever).map_err(err)? })),
        "copies" => Ok(json!(*lib.copies.groups())),
        "copies_of" => Ok(json!(lib.copies.group_of(a.id))),
        "leave_copies" => read!(lib.leave_copies(&a.ids, a.n != 0)),
        "clean_copies" => read!(if a.n == 0 { lib.clean(&a.groups, to_trash) } else { lib.clean(&a.groups, forever) }),
        "clean_progress" => Ok(json!(lib.copies.progress())),
        "clean_stop" => { lib.copies.stop(); Ok(Value::Null) }
        "onboarded" => write!(lib.db().set("onboarded", &true)),
        "whole" => { let on = a.n != 0; settings(lib, |l| l.db().set("whole", &on)) }
        "add_folder" => {
            // macOS reports changes under the real path, not under the symlink
            let p = if cfg!(windows) { a.path } else { std::fs::canonicalize(&a.path).ok().and_then(|p| p.into_os_string().into_string().ok()).unwrap_or(a.path) };
            edit(lib, "folders", |l| if !p.is_empty() && !l.contains(&p) { l.push(p.clone()) })?;
            edit(lib, "excluded", |l| l.retain(|e| !lib.rules.under(e, &p)))
        }
        "remove_folder" => edit(lib, "folders", |l| l.retain(|p| *p != a.path)),
        "hide_folder" => {
            let file = lib.db().file(a.id).ok_or("The photo is gone.")?;
            let Some(dir) = lib.rules.parent(&file.path).map(str::to_string) else { return Ok(Value::Null) };
            edit(lib, "excluded", |l| if !l.contains(&dir) { l.push(dir.clone()) })?;
            Ok(json!(dir))
        }
        "unhide_folder" => edit(lib, "excluded", |l| l.retain(|p| *p != a.path)),
        "min_size" => settings(lib, |l| l.db().set("min_size", &a.n.max(0))),
        "update_check" => {
            let m = update::manifest(None)?;
            // Until there is a file for this system, the new version is not offered.
            let version = if m.files.contains_key(update::os()) { m.version } else { env!("CARGO_PKG_VERSION").into() };
            Ok(json!({ "version": version, "notes": m.notes }))
        }
        "update_progress" => { let (done, all) = *update::PROGRESS.lock().unwrap(); Ok(json!({ "done": done, "all": all })) }
        "rescan" => { lib.rescan(); Ok(Value::Null) }
        _ => Err(format!("Unknown command {cmd}")),
    }
}
fn to_trash(files: &[PathBuf]) {
    #[allow(unused_mut)]
    let mut bin = trash::TrashContext::default();
    // Without Finder, so macOS does not ask for another permission.
    #[cfg(target_os = "macos")]
    trash::macos::TrashContextExtMacos::set_delete_method(&mut bin, trash::macos::DeleteMethod::NsFileManager);
    if bin.delete_all(files).is_err() { for f in files { if f.exists() { let _ = bin.delete(f); } } }
}
fn forever(files: &[PathBuf]) { for f in files { let _ = std::fs::remove_file(f); } }
fn settings(lib: &Library, f: impl FnOnce(&Library) -> rusqlite::Result<()>) -> Result<Value, String> {
    f(lib).map_err(|e| e.to_string())?;
    lib.touch();
    lib.rescan();
    Ok(Value::Null)
}
fn edit(lib: &Library, key: &str, f: impl FnOnce(&mut Vec<String>)) -> Result<Value, String> {
    settings(lib, |l| {
        let db = l.db();
        let mut list: Vec<String> = db.get(key).unwrap_or_default();
        f(&mut list);
        db.set(key, &list)
    })
}
