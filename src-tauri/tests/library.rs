use image::{Rgb, RgbImage};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use suplik::{db::Filter, library::Library, rules::{Os, Rules, fold}, thumbs};

struct Env { _tmp: tempfile::TempDir, root: PathBuf, data: PathBuf, lib: Arc<Library> }
fn env() -> Env {
    let tmp = tempfile::Builder::new().prefix("suplik").tempdir().unwrap();
    let base = fs::canonicalize(tmp.path()).unwrap();
    let (root, data) = (base.join("foto"), base.join("data"));
    fs::create_dir_all(&root).unwrap();
    let lib = suplik::open(&data, "/nikde").unwrap();
    lib.db().set("folders", &[root.to_str().unwrap()]).unwrap();
    lib.db().set("min_size", &0).unwrap();
    Env { _tmp: tmp, root, data, lib }
}
fn photo(p: &Path, seed: u8) {
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    RgbImage::from_fn(64 + seed as u32, 48, |x, y| Rgb([x as u8 ^ seed, y as u8, seed])).save(p).unwrap();
}
fn all(l: &Library) -> Vec<i64> { l.db().list(&Filter::default()).unwrap().iter().map(|r| r.0).collect() }
fn find(l: &Library, text: &str) -> Vec<i64> { l.db().list(&Filter { text: text.into(), ..Default::default() }).unwrap().iter().map(|r| r.0).collect() }
fn wait(what: &str, f: impl Fn() -> bool) {
    let t = Instant::now();
    while !f() { assert!(t.elapsed() < Duration::from_secs(15), "nedočkal se: {what}"); std::thread::sleep(Duration::from_millis(50)) }
}

#[test]
fn finds_and_forgets_but_keeps_tags() {
    let e = env();
    photo(&e.root.join("Dovolená 2024/a.jpg"), 1);
    photo(&e.root.join("Dovolená 2024/100CANON/b.png"), 2);
    photo(&e.root.join("node_modules/x.jpg"), 3);
    fs::write(e.root.join("text.txt"), "nic").unwrap();
    e.lib.scan().unwrap();
    assert_eq!(all(&e.lib).len(), 2);
    assert_eq!(find(&e.lib, "DOVOLENA").len(), 2);

    let a = find(&e.lib, "a.jpg");
    assert_eq!(e.lib.db().add_tag(&a, "  Moře ").unwrap().name, "Moře");
    assert_eq!(e.lib.db().add_tag(&a, "more").unwrap().n, 0); // tentýž štítek bez diakritiky
    assert_eq!(find(&e.lib, "moře"), a);

    // odpojení disku a návrat
    fs::rename(&e.root, e.root.with_extension("pryc")).unwrap();
    e.lib.scan().unwrap();
    assert!(all(&e.lib).is_empty());
    fs::rename(e.root.with_extension("pryc"), &e.root).unwrap();
    e.lib.scan().unwrap();
    assert_eq!(find(&e.lib, "moře"), a);
}
#[test]
fn moved_photo_keeps_tags_and_copy_does_not_inherit() {
    let e = env();
    photo(&e.root.join("a.jpg"), 1);
    photo(&e.root.join("b.jpg"), 2);
    e.lib.scan().unwrap();
    let a = find(&e.lib, "a.jpg");
    e.lib.db().add_tag(&a, "Babička").unwrap();
    fs::create_dir(e.root.join("Album")).unwrap();
    fs::rename(e.root.join("a.jpg"), e.root.join("Album/jinak.jpg")).unwrap();
    e.lib.scan().unwrap();
    assert_eq!(find(&e.lib, "jinak"), a);
    assert_eq!(find(&e.lib, "babicka"), a);
    // přepsání jiné fotky přesunem: štítek jde s obsahem
    fs::rename(e.root.join("Album/jinak.jpg"), e.root.join("b.jpg")).unwrap();
    e.lib.scan().unwrap();
    assert_eq!(all(&e.lib), a);
    let m = fs::metadata(e.root.join("b.jpg")).unwrap().modified().unwrap();
    fs::copy(e.root.join("b.jpg"), e.root.join("kopie.jpg")).unwrap();
    fs::File::options().write(true).open(e.root.join("kopie.jpg")).unwrap().set_modified(m).unwrap();
    e.lib.scan().unwrap();
    assert_eq!(all(&e.lib).len(), 2);
    assert_eq!(find(&e.lib, "babicka"), a);
}
#[test]
fn suggestions_accept_dismiss_undo() {
    let e = env();
    for i in 0..3 { photo(&e.root.join(format!("Svatba/{i}.jpg")), i) }
    e.lib.scan().unwrap();
    let ids = all(&e.lib);
    let open = || e.lib.db().list(&Filter { suggestion: "svatba".into(), ..Default::default() }).unwrap().len();
    let mut db = e.lib.db();
    db.dismiss(&ids[..1], "svatba").unwrap();
    assert_eq!(db.accept(&ids, "svatba").unwrap().n, 2);
    drop(db);
    assert_eq!(open(), 0);
    e.lib.db().undo().unwrap();
    assert_eq!(open(), 2);
    e.lib.db().undo().unwrap();
    assert_eq!(open(), 3);
}
#[test]
fn merge_tags_by_rename() {
    let e = env();
    photo(&e.root.join("a.jpg"), 1);
    photo(&e.root.join("b.jpg"), 2);
    e.lib.scan().unwrap();
    let ids = all(&e.lib);
    let mut db = e.lib.db();
    db.add_tag(&ids, "Kočka").unwrap();
    db.add_tag(&ids[..1], "Kocour").unwrap();
    db.rename_tag(2, "kočka").unwrap();
    assert_eq!(serde_json::to_value(db.overview().unwrap()).unwrap()["tags"], serde_json::json!([{ "id": 1, "name": "Kočka", "n": 2 }]));
}
#[test]
fn watches_live_changes() {
    let e = env();
    photo(&e.root.join("a.jpg"), 1);
    e.lib.start();
    wait("první sken", || e.lib.progress().finished && all(&e.lib).len() == 1);
    std::thread::sleep(Duration::from_millis(500));
    let a = all(&e.lib);
    e.lib.db().add_tag(&a, "Pes").unwrap();
    photo(&e.root.join("Nová/n.jpg"), 5);
    wait("nová fotka v nové složce", || all(&e.lib).len() == 2);
    fs::rename(e.root.join("a.jpg"), e.root.join("Nová/a2.jpg")).unwrap();
    wait("přesun", || find(&e.lib, "a2.jpg") == a && find(&e.lib, "pes") == a && all(&e.lib).len() == 2);
    fs::remove_dir_all(e.root.join("Nová")).unwrap();
    wait("smazaná složka", || all(&e.lib).is_empty());
    e.lib.close();
}
#[test]
fn thumbnails_are_cached_and_refreshed() {
    let e = env();
    let p = e.root.join("a.jpg");
    RgbImage::from_pixel(2000, 1000, Rgb([200, 30, 30])).save(&p).unwrap();
    e.lib.scan().unwrap();
    let id = all(&e.lib)[0];
    let dir = e.data.join("nahledy");
    let get = || { let a = thumbs::serve(&e.lib, &dir, &format!("/thumb/{id}")); assert_eq!(a.status, 200); image::load_from_memory(&a.body).unwrap().to_rgb8() };
    assert_eq!(get().dimensions(), (480, 240));
    let cached = dir.join(format!("{:02x}/{id}.jpg", id & 255));
    let first = fs::metadata(&cached).unwrap().modified().unwrap();
    get();
    assert_eq!(fs::metadata(&cached).unwrap().modified().unwrap(), first); // podruhé z cache
    RgbImage::from_pixel(1000, 2000, Rgb([30, 30, 200])).save(&p).unwrap();
    e.lib.scan().unwrap();
    assert_eq!(all(&e.lib), [id]);
    assert_eq!(get().dimensions(), (240, 480)); // upravená fotka má nový náhled
    fs::write(e.root.join("vadna.jpg"), b"tohle neni fotka").unwrap();
    e.lib.scan().unwrap();
    thumbs::serve(&e.lib, &dir, &format!("/thumb/{}", find(&e.lib, "vadna")[0]));
    for bad in ["/thumb/../../etc/passwd", "/thumb/999", "/", "/full/x"] { assert_eq!(thumbs::serve(&e.lib, &dir, bad).status, 404) }
}
#[test]
fn windows_paths() {
    let r = Rules::new(Os::Windows, "C:\\Users\\Jana");
    let c = vec!["C:\\".to_string()];
    let inc = |p: &str| r.included(p, &c, &["C:\\Users\\Jana\\Skryté".into()], false);
    assert!(inc("C:\\Users\\Jana\\Pictures\\a.jpg"));
    assert!(inc("c:\\users\\jana\\a.JPG"));
    assert!(inc("C:\\Fotky\\Windows\\a.jpg"));
    assert!(!inc("C:\\Windows\\Web\\a.jpg"));
    assert!(!inc("C:\\Program Files\\X\\a.jpg"));
    assert!(!inc("C:\\Users\\Jana\\AppData\\Local\\a.jpg"));
    assert!(!inc("C:\\Users\\Jana\\Skryté\\a.jpg"));
    assert!(!inc("D:\\a.jpg"));
    assert_eq!(r.suggest("C:\\Users\\Jana\\Pictures\\Léto u moře\\DCIM\\101APPLE\\a.jpg"), "Léto u moře");
    assert_eq!(r.suggest("C:\\Users\\Jana\\Pictures\\a.jpg"), "");
    assert_eq!(r.suggest("E:\\Svatba\\a.jpg"), "Svatba");
    assert_eq!(r.suggest("C:\\Users\\Petr\\Desktop\\a.jpg"), "");
    assert_eq!(r.parent("C:\\a.jpg"), Some("C:\\"));
    assert_eq!(r.parent("C:\\"), None);
}
#[test]
fn mac_paths() {
    let r = Rules::new(Os::Mac, "/Users/jana");
    let c = vec!["/Users/jana".to_string()];
    assert!(!r.included("/Users/jana/Library/x/a.jpg", &c, &[], false));
    assert!(!r.included("/Users/jana/Pictures/Knihovna.photoslibrary/a.jpg", &c, &[], false));
    assert!(!r.included("/Users/janata/a.jpg", &c, &[], false));
    assert_eq!(r.suggest("/Users/jana/Pictures/2024/a.jpg"), "");
    assert_eq!(r.suggest("/Volumes/FLASHKA/a.jpg"), "");
    assert_eq!(r.key("/Users/jana/Léto"), r.key("/users/JANA/Le\u{301}to"));
    assert_eq!(fold("  Příliš Žluťoučký "), "prilis zlutoucky");
}
#[test]
fn heic_without_system_codec() {
    // Vlastní dekodér, ne systémový: přesně tohle se použije na Windows.
    let img = thumbs::own_heif(Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/zkouska.heic")), 1).unwrap();
    assert_eq!((img.width(), img.height()), (128, 128));
    assert!(thumbs::own_heif(Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/icons/icon.png")), 1).is_none());
}
#[test]
fn raw_preview_is_the_largest_jpeg() {
    let jpeg = |w, h| { let mut b = vec![]; image::codecs::jpeg::JpegEncoder::new(&mut b).encode_image(&RgbImage::new(w, h)).unwrap(); b };
    let file = [b"II*\0nejaka data".to_vec(), jpeg(160, 120), vec![0xff, 0xd8, 0xff], jpeg(1200, 800), vec![7; 500]].concat();
    let (b, side) = suplik::raw::preview(&file).unwrap();
    assert_eq!(side, 1200);
    assert_eq!(image::load_from_memory(b).unwrap().height(), 800);
    assert!(suplik::raw::preview(&[0xff, 0xd8, 0xff]).is_none());
    assert!(suplik::raw::preview(b"").is_none());
}
#[test]
fn removed_photo_comes_back_with_tags() {
    let e = env();
    photo(&e.root.join("a.jpg"), 1);
    photo(&e.root.join("b.jpg"), 2);
    e.lib.scan().unwrap();
    let (a, b) = (find(&e.lib, "a.jpg")[0], find(&e.lib, "b.jpg")[0]);
    e.lib.db().add_tag(&[a], "Moře").unwrap();
    // místo Koše se soubor jen odsune stranou, „b“ se smazat nepovede
    let bin = e.data.join("kos.jpg");
    let left = e.lib.remove(&[a, b, 999], |files| for f in files { if f.ends_with("a.jpg") { fs::rename(f, &bin).unwrap() } }).unwrap();
    assert_eq!(left, [b]);
    assert_eq!(all(&e.lib), [b]);
    fs::rename(&bin, e.root.join("a.jpg")).unwrap();
    e.lib.scan().unwrap();
    assert_eq!(find(&e.lib, "moře"), [a]);
}
#[test]
fn late_and_broken_thumbnails_still_answer() {
    let e = env();
    assert_eq!(thumbs::answer(&e.lib, &e.data, "/thumb/1", true).status, 503);
    let pool = thumbs::Pool::start();
    let (tx, rx) = std::sync::mpsc::channel();
    for _ in 0..2000 { let tx = tx.clone(); pool.push(move |late| { if !late { std::thread::sleep(Duration::from_millis(1)) } tx.send(late).unwrap() }) }
    drop(tx);
    let answers: Vec<bool> = rx.iter().collect();
    assert_eq!(answers.len(), 2000); // žádný požadavek se neztratil
    assert!(answers.contains(&true));
}
