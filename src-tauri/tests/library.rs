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
    let lib = suplik::open(&data, "/nowhere").unwrap();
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
    while !f() { assert!(t.elapsed() < Duration::from_secs(15), "timed out: {what}"); std::thread::sleep(Duration::from_millis(50)) }
}

#[test]
fn finds_and_forgets_but_keeps_tags() {
    let e = env();
    photo(&e.root.join("Dovolená 2024/a.jpg"), 1);
    photo(&e.root.join("Dovolená 2024/100CANON/b.png"), 2);
    photo(&e.root.join("node_modules/x.jpg"), 3);
    fs::write(e.root.join("text.txt"), "nothing").unwrap();
    e.lib.scan().unwrap();
    assert_eq!(all(&e.lib).len(), 2);
    assert_eq!(find(&e.lib, "DOVOLENA").len(), 2);

    let a = find(&e.lib, "a.jpg");
    assert_eq!(e.lib.db().add_tag(&a, "  Moře ").unwrap().name, "Moře");
    assert_eq!(e.lib.db().add_tag(&a, "more").unwrap().n, 0); // the same tag without diacritics
    assert_eq!(find(&e.lib, "moře"), a);

    // disk unplugged and back
    fs::rename(&e.root, e.root.with_extension("away")).unwrap();
    e.lib.scan().unwrap();
    assert!(all(&e.lib).is_empty());
    fs::rename(e.root.with_extension("away"), &e.root).unwrap();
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
    // another photo overwritten by a move: the tag follows the content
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
    wait("first scan", || e.lib.progress().finished && all(&e.lib).len() == 1);
    std::thread::sleep(Duration::from_millis(500));
    let a = all(&e.lib);
    e.lib.db().add_tag(&a, "Pes").unwrap();
    photo(&e.root.join("Nová/n.jpg"), 5);
    wait("new photo in a new folder", || all(&e.lib).len() == 2);
    fs::rename(e.root.join("a.jpg"), e.root.join("Nová/a2.jpg")).unwrap();
    wait("move", || find(&e.lib, "a2.jpg") == a && find(&e.lib, "pes") == a && all(&e.lib).len() == 2);
    fs::remove_dir_all(e.root.join("Nová")).unwrap();
    wait("deleted folder", || all(&e.lib).is_empty());
    e.lib.close();
}
#[test]
fn thumbnails_are_cached_and_refreshed() {
    let e = env();
    let p = e.root.join("a.jpg");
    RgbImage::from_pixel(2000, 1000, Rgb([200, 30, 30])).save(&p).unwrap();
    e.lib.scan().unwrap();
    let id = all(&e.lib)[0];
    let dir = e.data.join("thumbs");
    let get = || { let a = thumbs::serve(&e.lib, &dir, &format!("/thumb/{id}")); assert_eq!(a.status, 200); image::load_from_memory(&a.body).unwrap().to_rgb8() };
    assert_eq!(get().dimensions(), (480, 240));
    let cached = dir.join(format!("{:02x}/{id}.jpg", id & 255));
    let first = fs::metadata(&cached).unwrap().modified().unwrap();
    get();
    assert_eq!(fs::metadata(&cached).unwrap().modified().unwrap(), first); // from the cache the second time
    RgbImage::from_pixel(1000, 2000, Rgb([30, 30, 200])).save(&p).unwrap();
    e.lib.scan().unwrap();
    assert_eq!(all(&e.lib), [id]);
    assert_eq!(get().dimensions(), (240, 480)); // an edited photo gets a new thumbnail
    fs::write(e.root.join("broken.jpg"), b"not a photo").unwrap();
    e.lib.scan().unwrap();
    thumbs::serve(&e.lib, &dir, &format!("/thumb/{}", find(&e.lib, "broken")[0]));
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
    // Our own decoder, not the system one: exactly what Windows uses.
    let img = thumbs::own_heif(Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/sample.heic")), 1).unwrap();
    assert_eq!((img.width(), img.height()), (128, 128));
    assert!(thumbs::own_heif(Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/icons/icon.png")), 1).is_none());
}
#[test]
fn raw_preview_is_the_largest_jpeg() {
    let jpeg = |w, h| { let mut b = vec![]; image::codecs::jpeg::JpegEncoder::new(&mut b).encode_image(&RgbImage::new(w, h)).unwrap(); b };
    let file = [b"II*\0some data".to_vec(), jpeg(160, 120), vec![0xff, 0xd8, 0xff], jpeg(1200, 800), vec![7; 500]].concat();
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
    // instead of the trash the file is just moved aside, “b” fails to delete
    let bin = e.data.join("trash.jpg");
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
    assert_eq!(answers.len(), 2000); // no request was lost
    assert!(answers.contains(&true));
}
#[test]
fn update_accepts_only_signed_and_intact_files() {
    use ed25519_dalek::{Signer, SigningKey};
    use sha2::{Digest, Sha256};
    use suplik::update::{Target, hex, newer, save, swap, verify};
    let key = SigningKey::from_bytes(&[7; 32]);
    let public = hex(key.verifying_key().as_bytes());
    let sign = |d: &str| hex(&key.sign(d.as_bytes()).to_bytes());
    let good = r#"{"version":"1.2.0","notes":["a"],"files":{"windows":{"name":"Suplik.exe","size":3,"sha256":"00"}}}"#;
    assert_eq!(verify(&public, good.as_bytes(), &sign(good)).unwrap().version, "1.2.0");
    assert!(verify(&public, good.replace("1.2.0", "9.9.9").as_bytes(), &sign(good)).is_err()); // tampered content
    assert!(verify(&hex(SigningKey::from_bytes(&[8; 32]).verifying_key().as_bytes()), good.as_bytes(), &sign(good)).is_err()); // someone else's key
    for bad in ["", "zz", &"0".repeat(128)] { assert!(verify(&public, good.as_bytes(), bad).is_err()) }
    for name in ["../a", "C:\\\\a", "a/b"] { let m = good.replace("Suplik.exe", name); assert!(verify(&public, m.as_bytes(), &sign(&m)).is_err(), "{name}") }
    assert!(newer("1.10.0", "1.9.9") && !newer("1.0.0", "1.0.0") && !newer("0.9.0", "1.0.0") && !newer("1.0", "0.1.0"));

    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("new");
    let data = vec![5u8; 200_000];
    let t = Target { name: "x".into(), size: data.len() as u64, sha256: hex(&Sha256::digest(&data)) };
    let mut last = 0;
    save(&mut &data[..], &file, &t, |n| last = n).unwrap();
    assert_eq!((last, fs::read(&file).unwrap()), (t.size, data.clone()));
    let mut wrong = data.clone();
    wrong[100] = 6;
    for bad in [&wrong[..], &data[1..], &[data.clone(), vec![1]].concat()[..]] {
        assert!(save(&mut &bad[..], &file, &t, |_| ()).is_err());
        assert!(!file.exists()); // a bad file is not left behind
    }
    let program = dir.path().join("Šuplík.exe");
    fs::write(&program, "old").unwrap();
    assert!(swap(&program, &file).is_err()); // the new one is missing, the old one is put back
    assert_eq!(fs::read_to_string(&program).unwrap(), "old");
    fs::write(&file, "new").unwrap();
    swap(&program, &file).unwrap();
    assert_eq!(fs::read_to_string(&program).unwrap(), "new");
}
/// Really puts a file in the trash, so run it only on a throwaway machine: cargo test -- --ignored
#[test]
#[ignore]
fn trash_really_holds_the_file() {
    let e = env();
    let name = format!("suplik-test-{}.jpg", std::process::id());
    photo(&e.root.join(&name), 9);
    e.lib.scan().unwrap();
    let id = all(&e.lib)[0];
    let r = suplik::api::call(&e.lib, "trash", serde_json::json!({ "ids": [id] })).unwrap();
    assert_eq!(r, serde_json::json!({ "left": [] }));
    assert!(!e.root.join(&name).exists() && all(&e.lib).is_empty());
    #[cfg(any(windows, target_os = "linux"))]
    {
        let item = trash::os_limited::list().unwrap().into_iter().find(|i| i.name.to_string_lossy().starts_with("suplik-test")).expect("not in the trash");
        trash::os_limited::restore_all([item]).unwrap();
        e.lib.scan().unwrap();
        assert_eq!(all(&e.lib), [id]);
    }
}
