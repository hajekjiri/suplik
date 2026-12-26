use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};
use suplik::{db::Filter, duplicates::{Candidate, Cleaned, Group, Kind, Plan, Why, place, same_folder, suggest}, library::Library, rules::{Os, Rules}};

struct Env { _tmp: tempfile::TempDir, root: PathBuf, bin: PathBuf, data: PathBuf, lib: Arc<Library> }
fn env() -> Env {
    let tmp = tempfile::Builder::new().prefix("suplik").tempdir().unwrap();
    let base = fs::canonicalize(tmp.path()).unwrap();
    let (root, bin, data) = (base.join("foto"), base.join("bin"), base.join("data"));
    fs::create_dir_all(&root).unwrap();
    fs::create_dir_all(&bin).unwrap();
    let lib = open(&data, &root);
    Env { _tmp: tmp, root, bin, data, lib }
}
fn open(data: &Path, root: &Path) -> Arc<Library> {
    let lib = suplik::open(data, "/nowhere").unwrap();
    lib.db().set("folders", &[root.to_str().unwrap()]).unwrap();
    lib.db().set("min_size", &0).unwrap();
    lib
}
impl Env {
    /// Content is given by `seed`; everything is equally large and begins the same, so only the full hash tells them apart.
    fn put(&self, path: &str, seed: u8) -> PathBuf {
        let p = self.root.join(path);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, [vec![7; 40_000], vec![seed; 10]].concat()).unwrap();
        p
    }
    fn look(&self) { self.lib.scan().unwrap(); self.lib.find_copies().unwrap() }
    fn id(&self, text: &str) -> i64 {
        let l = self.lib.db().list(&Filter { text: text.into(), ..Default::default() }).unwrap();
        assert_eq!(l.len(), 1, "{text}");
        l[0].0
    }
    fn groups(&self) -> Vec<Group> { self.lib.copies.groups().to_vec() }
    fn clean(&self, keep: &[i64], drop: &[i64]) -> Cleaned { self.lib.clean(&[Plan { keep: keep.into(), drop: drop.into() }], |f| self.trash(f)).unwrap() }
    /// The rename keeps size and time, just like the real trash.
    fn trash(&self, files: &[PathBuf]) { for f in files { fs::rename(f, self.bin.join(f.strip_prefix(&self.root).unwrap().to_str().unwrap().replace(['/', '\\'], "_"))).unwrap() } }
    fn tags(&self, id: i64) -> Vec<String> {
        let d = serde_json::to_value(self.lib.db().details(&[id]).unwrap()).unwrap();
        d[0]["tags"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap().to_string()).collect()
    }
}
fn untouched(_: &[PathBuf]) { panic!("nothing may be deleted") }

#[test]
fn finds_only_identical_and_follows_changes() {
    let e = env();
    e.put("Svatba/a.jpg", 1);
    e.put("a (1).jpg", 1);
    e.put("other.jpg", 2); // same size and beginning, different end
    fs::write(e.root.join("empty1.jpg"), "").unwrap();
    fs::write(e.root.join("empty2.jpg"), "").unwrap();
    for n in ["s1.jpg", "s2.jpg"] { fs::write(e.root.join(n), "small").unwrap() }
    e.look();
    let g = e.groups();
    assert_eq!(g.len(), 2);
    let g = g.iter().find(|g| g.size > 1000).unwrap();
    assert_eq!(g.copies.iter().map(|c| (c.name.as_str(), c.drop)).collect::<Vec<_>>(), [("a.jpg", false), ("a (1).jpg", true)]);
    // edited, new and vanished
    e.put("Svatba/a.jpg", 3);
    fs::File::options().write(true).open(e.root.join("Svatba/a.jpg")).unwrap().set_modified(SystemTime::now() + Duration::from_secs(5)).unwrap();
    e.put("new.jpg", 2);
    fs::remove_file(e.root.join("s2.jpg")).unwrap();
    e.look();
    let g = e.groups();
    assert_eq!(g.len(), 1);
    assert_eq!(g[0].copies.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["other.jpg", "new.jpg"]);
}
#[test]
fn nothing_is_read_again_after_a_restart() {
    let e = env();
    let a = e.put("a.jpg", 1);
    e.put("b.jpg", 1);
    e.look();
    assert_eq!(e.groups().len(), 1);
    // Other content, but the same size and time: only somebody who reads the file would notice.
    let time = fs::metadata(&a).unwrap().modified().unwrap();
    e.put("a.jpg", 9);
    fs::File::options().write(true).open(&a).unwrap().set_modified(time).unwrap();
    let again = open(&e.data, &e.root);
    again.scan().unwrap();
    again.find_copies().unwrap();
    assert_eq!(again.copies.groups().len(), 1);
    // The deletion does notice.
    let c = again.copies.groups()[0].copies.clone();
    let r = again.clean(&[Plan { keep: vec![c[0].id], drop: vec![c[1].id] }], untouched).unwrap();
    assert_eq!(r.skipped, [(c[1].id, Why::Changed)]);
}
#[test]
fn cleaning_moves_tags_and_restoring_brings_them_back() {
    let e = env();
    e.put("Moře/a.jpg", 1);
    let b = e.put("kopie/b.jpg", 1);
    e.look();
    let (a, b_id) = (e.id("a.jpg"), e.id("b.jpg"));
    e.lib.db().add_tag(&[b_id], "Babička").unwrap();
    e.lib.db().add_tag(&[a, b_id], "Léto").unwrap();
    let r = e.clean(&[a], &[b_id]);
    assert_eq!((r.removed, r.left, r.skipped, r.bytes), (vec![b_id], vec![], vec![], 40_010));
    assert!(e.groups().is_empty());
    e.lib.db().undo().unwrap(); // must not take away what was moved over
    assert_eq!(e.tags(a), ["Babička", "Léto"]);
    fs::rename(e.bin.join("kopie_b.jpg"), &b).unwrap();
    e.look();
    assert_eq!(e.id("b.jpg"), b_id);
    assert_eq!(e.tags(b_id), ["Babička", "Léto"]);
    assert_eq!(e.groups().len(), 1);
}
#[test]
fn the_last_copy_never_goes() {
    let e = env();
    for n in ["a.jpg", "b.jpg", "c.jpg"] { e.put(n, 1); }
    e.put("d.jpg", 2);
    e.look();
    let (a, b, c, d) = (e.id("a.jpg"), e.id("b.jpg"), e.id("c.jpg"), e.id("d.jpg"));
    let why = |keep: &[i64], drop: &[i64]| e.lib.clean(&[Plan { keep: keep.into(), drop: drop.into() }], untouched).unwrap().skipped;
    assert_eq!(why(&[], &[a, b, c]), [(a, Why::Alone), (b, Why::Alone), (c, Why::Alone)]);
    assert_eq!(why(&[a], &[a, b, c]).len(), 3); // the one to keep is also to be deleted
    assert_eq!(why(&[999], &[a]), [(a, Why::Alone)]);
    assert_eq!(why(&[d], &[a]), [(a, Why::Changed)]); // not a copy at all
    assert_eq!(why(&[a], &[999]), [(999, Why::Unreadable)]);
    // two groups that rely on each other
    let circle = [Plan { keep: vec![a], drop: vec![b] }, Plan { keep: vec![b], drop: vec![c, a] }];
    let r = e.lib.clean(&circle, |f| e.trash(f)).unwrap();
    assert_eq!(r.removed, [b]);
    assert_eq!(r.skipped, [(c, Why::Alone), (a, Why::Same)]);
    // the kept one vanished meanwhile
    fs::remove_file(e.root.join("a.jpg")).unwrap();
    assert_eq!(why(&[a], &[c]), [(c, Why::Alone)]);
    assert!(e.root.join("c.jpg").exists());
}
#[test]
fn failed_deletion_and_lost_copy_are_reported() {
    let e = env();
    for i in 0..60u8 { e.put(&format!("x/{i}.jpg"), i); e.put(&format!("y/{i}.jpg"), i); }
    e.look();
    assert_eq!(e.groups().len(), 60);
    let plans: Vec<Plan> = e.groups().iter().map(|g| Plan { keep: vec![g.copies[0].id], drop: vec![g.copies[1].id] }).collect();
    let r = e.lib.clean(&plans, |_| ()).unwrap();
    assert_eq!((r.removed.len(), r.left.len()), (0, 60));
    // Deleting one path takes the other one too, as with one disk connected twice: stop at once.
    let r = e.lib.clean(&plans, |f| for f in f { for d in ["x", "y"] { let _ = fs::remove_file(e.root.join(d).join(f.file_name().unwrap())); } }).unwrap();
    assert!(!r.lost.is_empty() && r.removed.len() <= 25);
    assert_eq!(r.removed.len() + r.skipped.len(), 60);
}
#[cfg(unix)]
#[test]
fn two_paths_to_one_file_are_not_duplicates() {
    let e = env();
    let a = e.put("x/a.jpg", 1);
    fs::hard_link(&a, e.root.join("link.jpg")).unwrap();
    let alias = e.root.with_extension("alias");
    std::os::unix::fs::symlink(&e.root, &alias).unwrap();
    e.lib.db().set("folders", &[e.root.to_str().unwrap(), alias.to_str().unwrap()]).unwrap();
    e.look();
    let ids: Vec<i64> = e.lib.db().list(&Filter::default()).unwrap().iter().map(|r| r.0).collect();
    assert_eq!(ids.len(), 4);
    assert!(e.groups().is_empty());
    for (i, id) in ids.iter().enumerate() {
        let r = e.lib.clean(&[Plan { keep: ids.iter().copied().filter(|k| k != id).collect(), drop: vec![ids[i]] }], untouched).unwrap();
        assert_eq!(r.skipped, [(*id, Why::Same)]);
    }
    assert_eq!(same_folder(&e.root.join("link.jpg"), &alias.join("other.jpg")), Some(true));
    assert_eq!(same_folder(&a, &e.root.join("link.jpg")), Some(false));
    // A real copy next to them is a duplicate and shows up once.
    e.put("b.jpg", 1);
    e.look();
    assert_eq!(e.groups()[0].copies.len(), 2);
}
#[test]
fn left_alone_until_another_copy_appears() {
    let e = env();
    e.put("Album/a.jpg", 1);
    e.put("Výběr/a.jpg", 1);
    e.look();
    let ids: Vec<i64> = e.groups()[0].copies.iter().map(|c| c.id).collect();
    e.lib.leave_copies(&ids, true).unwrap();
    assert_eq!((e.groups()[0].kind, e.lib.copies.counts().photos), (Kind::Left, 0));
    e.look();
    assert_eq!(e.groups()[0].kind, Kind::Left);
    e.put("Album/new.jpg", 1);
    e.look();
    let g = &e.groups()[0];
    assert_eq!(g.kind, Kind::Clean);
    assert_eq!(g.copies.iter().filter(|c| c.drop).map(|c| c.name.as_str()).collect::<Vec<_>>(), ["new.jpg"]);
    e.lib.leave_copies(&[], false).unwrap();
    assert_eq!(e.groups()[0].copies.iter().filter(|c| c.drop).count(), 2);
}
#[test]
fn moving_the_kept_copy_later_keeps_its_tags() {
    let e = env();
    let a = e.put("x/a.jpg", 1);
    let b = e.put("y/a.jpg", 1);
    let time = fs::metadata(&a).unwrap().modified().unwrap();
    fs::File::options().write(true).open(&b).unwrap().set_modified(time).unwrap(); // copying in Windows keeps the time
    e.look();
    let c = e.groups()[0].copies.clone();
    e.lib.db().add_tag(&[c[1].id], "Vánoce").unwrap();
    e.look();
    let c = e.groups()[0].copies.clone();
    e.clean(&[c[0].id], &[c[1].id]);
    // Both records now have the same name, size and time and neither file is in its place.
    fs::create_dir(e.root.join("z")).unwrap();
    fs::rename(&c[0].path, e.root.join("z/a.jpg")).unwrap();
    e.look();
    assert_eq!(e.tags(e.id("a.jpg")), ["Vánoce"]);
    // The same when the program finds out later that the file was gone for a while.
    fs::rename(e.root.join("z/a.jpg"), e.bin.join("away.jpg")).unwrap();
    e.look();
    fs::rename(e.bin.join("away.jpg"), e.root.join("a.jpg")).unwrap();
    e.look();
    assert_eq!(e.tags(e.id("a.jpg")), ["Vánoce"]);
}
#[test]
fn background_finds_them_too() {
    let e = env();
    e.put("a.jpg", 1);
    e.lib.start();
    let wait = |what: &str, f: &dyn Fn() -> bool| { let t = Instant::now(); while !f() { assert!(t.elapsed() < Duration::from_secs(20), "timed out: {what}"); std::thread::sleep(Duration::from_millis(50)) } };
    wait("scan", &|| e.lib.progress().finished);
    std::thread::sleep(Duration::from_millis(500));
    e.put("b.jpg", 1);
    wait("new copy", &|| e.lib.copies.counts().photos == 1);
    fs::remove_file(e.root.join("a.jpg")).unwrap();
    wait("vanished copy", &|| e.lib.copies.counts().photos == 0);
    std::thread::sleep(Duration::from_millis(2500));
    let rev = e.lib.rev();
    std::thread::sleep(Duration::from_millis(2500));
    assert_eq!(e.lib.rev(), rev); // when nothing happens, it does not keep waking the window
    e.lib.close();
}
#[test]
fn which_copy_stays() {
    let r = Rules::new(Os::Windows, "C:\\Users\\Jana");
    let c = |path: &'static str| Candidate { path, tagged: false, mtime: 5, disk: if path.starts_with('C') { 1 } else { 2 }, home: path.starts_with("C:\\Users\\Jana"), kept: false };
    let best = |list: &[Candidate]| -> (String, Vec<String>) {
        let s = suggest(&r, list);
        assert!(!s[0].drop);
        (list[s[0].index].path.into(), s.iter().filter(|s| s.drop).map(|s| list[s.index].path.to_string()).collect())
    };
    let wins = |a: Candidate, b: Candidate| {
        let (pa, pb) = (a.path.to_string(), b.path.to_string());
        let mut l = vec![a, b];
        assert_eq!(best(&l), (pa.clone(), vec![pb.clone()]));
        l.reverse();
        assert_eq!(best(&l), (pa, vec![pb]));
    };
    let (album, down) = ("C:\\Users\\Jana\\Pictures\\Svatba\\a.jpg", "C:\\Users\\Jana\\Downloads\\a.jpg");
    wins(c(album), c(down));
    wins(Candidate { tagged: true, ..c(down) }, c(album));
    wins(Candidate { kept: true, ..c(down) }, Candidate { tagged: true, ..c(album) });
    wins(c("C:\\Users\\Jana\\Pictures\\Svatba\\a (1).jpg"), c(down)); // the folder matters more than the name
    wins(c("C:\\Users\\Jana\\Pictures\\a.jpg"), c("C:\\Users\\Jana\\Pictures\\Záloha 2020\\Svatba\\a.jpg"));
    for copy in ["a (1).jpg", "a(12).jpg", "a – kopie.jpg", "a - Kopie (2).jpg", "a copy 2.jpg", "Copy of a.jpg"] {
        let p: &'static str = format!("C:\\Users\\Jana\\Downloads\\{copy}").leak();
        wins(Candidate { mtime: 9, ..c(down) }, c(p));
    }
    wins(Candidate { mtime: 1, ..c("C:\\Users\\Jana\\Downloads\\Paříž (2019).jpg") }, c("C:\\Users\\Jana\\Downloads\\b.jpg")); // a year is not a copy number
    wins(c("C:\\Users\\Jana\\Downloads\\a.jpg"), c("C:\\Users\\Jana\\Downloads\\a-1.jpg"));
    // Another disk is never suggested, not even when its copy looks better, and it does not replace the one in the computer.
    let away = Candidate { tagged: true, ..c("E:\\Svatba\\a.jpg") };
    assert_eq!(best(&[c("E:\\x\\b.jpg"), away, c(down)]), (down.into(), vec![]));
    assert_eq!(best(&[c("E:\\Svatba\\a.jpg"), c(down), c("C:\\Users\\Jana\\Downloads\\a (1).jpg")]), (down.into(), vec!["C:\\Users\\Jana\\Downloads\\a (1).jpg".into()]));
    assert_eq!(best(&[c("E:\\Svatba\\a.jpg"), c("E:\\a.jpg")]).1, ["E:\\a.jpg"]);
    assert_eq!(best(&[Candidate { kept: true, ..c(album) }, Candidate { kept: true, ..c(down) }]).1.len(), 0);
}
#[test]
fn clouds_are_recognised() {
    let (w, m) = (Rules::new(Os::Windows, "C:\\Users\\Jana"), Rules::new(Os::Mac, "/Users/jana"));
    for (r, dir, root, name) in [
        (&w, "C:\\Users\\Jana\\OneDrive\\Obrázky", "C:\\Users\\Jana\\OneDrive", "OneDrive"),
        (&w, "C:\\Users\\Jana\\OneDrive - Firma s.r.o\\Pictures\\x", "C:\\Users\\Jana\\OneDrive - Firma s.r.o", "OneDrive - Firma s.r.o"),
        (&w, "C:\\Users\\Jana\\iCloudDrive", "C:\\Users\\Jana\\iCloudDrive", "iCloud Drive"),
        (&w, "C:\\Users\\Jana\\Pictures\\iCloud Photos\\Photos", "C:\\Users\\Jana\\Pictures\\iCloud Photos", "iCloud Photos"),
        (&w, "D:\\Dropbox (Rodina)\\Léto", "D:\\Dropbox (Rodina)", "Dropbox (Rodina)"),
        (&w, "G:\\Můj disk\\Léto", "G:\\Můj disk", "Google Drive"),
        (&m, "/Users/jana/Library/Mobile Documents/com~apple~CloudDocs/Léto", "/Users/jana/Library/Mobile Documents", "iCloud Drive"),
        (&m, "/Users/jana/Library/CloudStorage/OneDrive-Personal/Léto", "/Users/jana/Library/CloudStorage/OneDrive-Personal", "OneDrive"),
        (&m, "/Users/jana/Library/CloudStorage/OneDrive-Firma", "/Users/jana/Library/CloudStorage/OneDrive-Firma", "OneDrive-Firma"),
        (&m, "/Users/jana/Library/CloudStorage/GoogleDrive-jana@example.com/My Drive/Léto", "/Users/jana/Library/CloudStorage/GoogleDrive-jana@example.com", "Google Drive"),
        (&m, "/Users/jana/Library/CloudStorage/Box-Box/Léto", "/Users/jana/Library/CloudStorage/Box-Box", "Box"),
        (&m, "/Users/jana/Dropbox", "/Users/jana/Dropbox", "Dropbox"),
    ] { let c = r.cloud(dir).expect(dir); assert_eq!((c.root, &*c.name), (root, name)) }
    for dir in ["C:\\Users\\Jana\\Pictures", "C:\\Users\\Jana\\Můj disk", "C:\\OneDriveTemp", "E:\\Záloha OneDrive"] { assert_eq!(w.cloud(dir), None, "{dir}") }
    for dir in ["/Users/jana/Library/CloudStorage", "/Users/jana/Pictures/Dropboxy", "/"] { assert_eq!(m.cloud(dir), None, "{dir}") }
    // The name of a cloud says nothing about the photo.
    assert_eq!(w.suggest("C:\\Users\\Jana\\OneDrive - Firma\\Pictures\\a.jpg"), "");
    assert_eq!(w.suggest("C:\\Users\\Jana\\OneDrive - Firma\\Svatba\\a.jpg"), "Svatba");
    assert_eq!(m.suggest("/Users/jana/Library/Mobile Documents/com~apple~CloudDocs/a.jpg"), "");
}
#[test]
fn cloud_copies_are_not_suggested_against_a_local_one() {
    let check = |r: &Rules, paths: &[(&str, bool)], keep: &str, drop: &[&str], away: &[&str]| {
        let mut l: Vec<Candidate> = paths.iter().map(|(p, tagged)| Candidate { path: p, tagged: *tagged, mtime: 5, disk: 1, home: true, kept: false }).collect();
        for _ in 0..2 {
            let s = suggest(r, &l);
            let some = |f: &dyn Fn(&&suplik::duplicates::Choice) -> bool| s.iter().filter(f).map(|c| l[c.index].path).collect::<Vec<_>>();
            assert_eq!((l[s[0].index].path, some(&|c| c.drop), some(&|c| c.away)), (keep, drop.to_vec(), away.to_vec()));
            l.reverse();
        }
    };
    let w = Rules::new(Os::Windows, "C:\\Users\\Jana");
    let (down, album) = ("C:\\Users\\Jana\\Downloads\\a.jpg", "C:\\Users\\Jana\\Pictures\\Svatba\\a.jpg");
    let (one, one2, firm) = ("C:\\Users\\Jana\\OneDrive\\Obrázky\\a.jpg", "C:\\Users\\Jana\\OneDrive\\Obrázky\\a (1).jpg", "C:\\Users\\Jana\\OneDrive - Firma\\Pictures\\a.jpg");
    check(&w, &[(album, false), (one, false)], album, &[], &[one]);
    check(&w, &[(down, false), (one, false)], one, &[down], &[]);
    check(&w, &[(down, false), (one2, false)], one2, &[down], &[]);
    check(&w, &[(down, true), (one, false)], down, &[], &[one]);
    check(&w, &[(one, false), (one2, false)], one, &[one2], &[]);
    check(&w, &[(album, false), (down, false), (one, false), (one2, false)], album, &[down], &[one, one2]);
    check(&w, &[(one, true), (firm, false)], one, &[], &[firm]); // two different clouds
    let m = Rules::new(Os::Mac, "/Users/jana");
    let (mac, icloud, google) = ("/Users/jana/Pictures/Léto/a.jpg", "/Users/jana/Library/Mobile Documents/com~apple~CloudDocs/a.jpg", "/Users/jana/Library/CloudStorage/GoogleDrive-j@example.com/My Drive/a.jpg");
    check(&m, &[(mac, false), (icloud, false)], mac, &[], &[icloud]);
    check(&m, &[("/Users/jana/Downloads/a.jpg", false), (google, false)], google, &["/Users/jana/Downloads/a.jpg"], &[]);
}
#[test]
fn places_in_words() {
    let w = Rules::new(Os::Windows, "C:\\Users\\Jana");
    for (p, text) in [("C:\\Users\\Jana\\Downloads\\a.jpg", "Stažené"), ("C:\\Users\\Jana\\Pictures\\Svatba\\a.jpg", "Obrázky › Svatba"), ("C:\\Users\\Jana\\a.jpg", "Domovská složka"), ("D:\\1\\2\\3\\4\\a.jpg", "Disk D: › … › 3 › 4"), ("D:\\1\\2\\3\\a.jpg", "Disk D: › 1 › 2 › 3"), ("E:\\a.jpg", "Disk E:"), ("E:\\Záloha\\1\\a.jpg", "Disk E: › Záloha › 1"), ("C:\\Users\\Jana\\OneDrive - Firma\\Pictures\\Léto\\a.jpg", "OneDrive - Firma › Obrázky › Léto"), ("C:\\Users\\Jana\\OneDrive\\a.jpg", "OneDrive"), ("G:\\Můj disk\\Léto\\a.jpg", "Google Drive › Léto"), ("\\\\nas\\foto\\a.jpg", "nas › foto")] { assert_eq!(place(&w, p), text) }
    let m = Rules::new(Os::Mac, "/Users/jana");
    for (p, text) in [("/Users/jana/Desktop/x/a.jpg", "Plocha › x"), ("/Users/jana/Library/Mobile Documents/com~apple~CloudDocs/Léto/a.jpg", "iCloud Drive › Léto"), ("/Users/jana/Library/CloudStorage/GoogleDrive-j@example.com/My Drive/Léto/a.jpg", "Google Drive › Léto"), ("/Volumes/FLASHKA/a.jpg", "Disk FLASHKA"), ("/Volumes/FLASHKA/Léto/a.jpg", "Disk FLASHKA › Léto"), ("/Users/janata/a.jpg", "Users › janata"), ("/a.jpg", "Hlavní složka disku")] { assert_eq!(place(&m, p), text) }
}
/// A database exactly as version 1.0.0 creates it.
#[test]
fn upgrade_from_1_0_0_keeps_everything() {
    let tmp = tempfile::tempdir().unwrap();
    let base = fs::canonicalize(tmp.path()).unwrap();
    let (root, data) = (base.join("foto"), base.join("data"));
    fs::create_dir_all(root.join("Svatba")).unwrap();
    fs::create_dir_all(&data).unwrap();
    for n in ["Svatba/a.jpg", "b.jpg"] { fs::write(root.join(n), "same photo").unwrap() }
    let size_time = |p: &Path| { let m = fs::metadata(p).unwrap(); (m.len() as i64, m.modified().unwrap().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_nanos() as i64) };
    let rules = Rules::new(suplik::rules::this_os(), "/nowhere");
    {
        let con = rusqlite::Connection::open(data.join("suplik.db")).unwrap();
        con.execute_batch(include_str!("data/schema-1.0.0.sql")).unwrap();
        for (id, n) in [(41, "Svatba/a.jpg"), (42, "b.jpg")] {
            let p = root.join(n.replace('/', std::path::MAIN_SEPARATOR_STR));
            let (s, t) = size_time(&p);
            let p = p.to_str().unwrap();
            con.execute("INSERT INTO photos(id,path,key,name,search,size,mtime,offline,sort,thumb_v) VALUES(?,?,?,?,?,?,?,0,1,'x')", rusqlite::params![id, p, rules.key(p), rules.name(p), p, s, t]).unwrap();
        }
        con.execute_batch("INSERT INTO suggestions VALUES(41,0,'Svatba','svatba'); INSERT INTO tags VALUES(7,'Teta','teta',1); INSERT INTO photo_tags VALUES(42,7); INSERT INTO dismissed VALUES(41,'svatba');").unwrap();
    }
    for _ in 0..2 {
        let lib = open(&data, &root);
        lib.scan().unwrap();
        lib.find_copies().unwrap();
        let d = serde_json::to_value(lib.db().details(&[41, 42]).unwrap()).unwrap();
        assert_eq!((d[0]["name"].as_str(), d[1]["name"].as_str()), (Some("a.jpg"), Some("b.jpg")));
        assert_eq!((d[0]["suggestions"].as_array().unwrap().len(), d[1]["tags"][0]["name"].as_str()), (0, Some("Teta")));
        assert_eq!(lib.db().list(&Filter::default()).unwrap().len(), 2);
        assert_eq!(lib.copies.groups()[0].copies.iter().map(|c| c.id).collect::<Vec<_>>(), [42, 41]); // the tagged one stays
    }
}

/// The smallest MOV that says how long it is.
fn mov(p: &Path, ms: u32, seed: u8) {
    let atom = |kind: &[u8; 4], body: &[u8]| [&(body.len() as u32 + 8).to_be_bytes(), &kind[..], body].concat();
    let head = [&[0; 12][..], &1000u32.to_be_bytes(), &ms.to_be_bytes(), &[0; 80]].concat();
    fs::write(p, [atom(b"ftyp", b"qt  \0\0\0\0"), atom(b"mdat", &[seed; 30_000]), atom(b"moov", &atom(b"mvhd", &head))].concat()).unwrap();
}
#[test]
fn live_photo_copy_goes_with_its_video() {
    let e = env();
    for (dir, seed) in [("Svatba", 1), ("Stažené", 1), ("Jiné", 2)] { e.put(&format!("{dir}/IMG_1.JPG"), 5); mov(&e.root.join(dir).join("IMG_1.MOV"), 2900, seed) }
    e.look();
    let g = e.groups();
    assert_eq!((g.len(), g[0].copies.len(), g[0].video), (1, 3, false)); // only the photo, its videos are not offered by themselves
    assert!(g[0].copies.iter().all(|c| c.live));
    let id = |dir: &str| g[0].copies.iter().find(|c| c.path.contains(dir)).unwrap().id;
    let r = e.clean(&[id("Svatba")], &[id("Stažené"), id("Jiné")]);
    assert_eq!((r.removed.len(), r.skipped.len()), (2, 0));
    assert!(e.root.join("Svatba/IMG_1.MOV").exists() && !e.root.join("Stažené/IMG_1.MOV").exists());
    // A different video is never deleted; without its photo it is listed by itself.
    assert!(e.root.join("Jiné/IMG_1.MOV").exists());
    assert_eq!(e.lib.db().list(&Filter { videos: true, ..Default::default() }).unwrap().len(), 1);
}
#[test]
fn large_videos_are_sampled_first_and_compared_before_deletion() {
    use std::io::{Seek, SeekFrom, Write};
    let e = env();
    const SIZE: u64 = 80 << 20;
    // `at` is where one byte differs
    let big = |name: &str, at: Option<u64>| {
        let mut f = fs::File::create(e.root.join(name)).unwrap();
        f.write_all(&[7; 20_000]).unwrap();
        f.set_len(SIZE).unwrap();
        if let Some(at) = at { f.seek(SeekFrom::Start(at)).unwrap(); f.write_all(&[1]).unwrap() }
    };
    big("a.mp4", None);
    big("b.mp4", None);
    big("end.mp4", Some(SIZE - 1));
    big("between.mp4", Some(1 << 20)); // no sample reads this place
    e.look();
    let g = e.groups();
    assert_eq!(g.len(), 1);
    assert!(g[0].video && g[0].copies.len() == 3 && !g[0].copies.iter().any(|c| c.name == "end.mp4"));
    let r = e.clean(&[e.id("a.mp4")], &[e.id("b.mp4"), e.id("between")]);
    assert_eq!(r.removed.len(), 1);
    assert_eq!(r.skipped, [(e.id("between"), Why::Changed)]);
    assert!(e.root.join("between.mp4").exists());
}
