use image::metadata::Orientation;
use image::{AnimationDecoder, Delay, DynamicImage, Frame, ImageFormat, Rgb, RgbImage, Rgba, RgbaImage};
use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use suplik::{api, db::Filter, library::Library, thumbs, turn};

const CORNERS: [[u8; 3]; 4] = [[220, 30, 30], [30, 200, 30], [30, 30, 220], [230, 230, 40]];
/// Every quarter has its own colour, so turning and mirroring cannot be mistaken for each other.
fn picture() -> DynamicImage { RgbImage::from_fn(96, 64, |x, y| Rgb(CORNERS[usize::from(x >= 48) + 2 * usize::from(y >= 32)])).into() }
/// Size and colours of the corners, which survive lossy formats.
fn look(img: &DynamicImage) -> (u32, u32, Vec<usize>) {
    let (rgb, w, h) = (img.to_rgb8(), img.width(), img.height());
    let near = |x, y| { let p = rgb.get_pixel(x, y).0; (0..4).min_by_key(|i| (0..3).map(|c| (i32::from(CORNERS[*i][c]) - i32::from(p[c])).pow(2)).sum::<i32>()).unwrap() };
    (w, h, vec![near(w / 5, h / 5), near(w * 4 / 5, h / 5), near(w / 5, h * 4 / 5), near(w * 4 / 5, h * 4 / 5)])
}
fn expected(exif: u8, by: u8) -> (u32, u32, Vec<usize>) {
    let mut img = picture();
    img.apply_orientation(Orientation::from_exif(exif).unwrap());
    for _ in 0..by { img = img.rotate90() }
    look(&img)
}
fn save(img: &DynamicImage, f: ImageFormat) -> Vec<u8> { let mut b = vec![]; img.write_to(&mut Cursor::new(&mut b), f).unwrap(); b }
fn segment(marker: u8, body: &[u8]) -> Vec<u8> { [&[0xff, marker][..], &(body.len() as u16 + 2).to_be_bytes(), body].concat() }
/// EXIF with the orientation between two other values.
fn exif(o: u16, big: bool) -> Vec<u8> {
    let s = |v: u16| if big { v.to_be_bytes() } else { v.to_le_bytes() };
    let l = |v: u32| if big { v.to_be_bytes() } else { v.to_le_bytes() };
    let entry = |tag, v| [&s(tag)[..], &s(3), &l(1), &s(v), &[0; 2]].concat();
    [&b"Exif\0\0"[..], if big { b"MM\0*" } else { b"II*\0" }, &l(8), &s(3), &entry(0x100, 96), &entry(0x112, o), &entry(0x128, 2), &l(0)].concat()
}
/// Puts segments behind SOI and JFIF.
fn with(segments: &[Vec<u8>]) -> Vec<u8> { let b = save(&picture(), ImageFormat::Jpeg); assert_eq!(b[3], 0xe0); [&b[..20], &segments.concat(), &b[20..]].concat() }
/// What a browser shows. The orientation is read by another reader than the one being tested.
fn shown(b: &[u8]) -> (u32, u32, Vec<usize>) {
    let mut img = image::load_from_memory(b).unwrap();
    if b.starts_with(&[0xff, 0xd8]) {
        let o = suplik::meta::turn(exif::Reader::new().read_from_container(&mut Cursor::new(b)).ok());
        img.apply_orientation(Orientation::from_exif(o).unwrap());
    }
    look(&img)
}
fn count(b: &[u8], what: &[u8]) -> usize { b.windows(what.len()).filter(|w| *w == what).count() }

struct Env { _tmp: tempfile::TempDir, root: PathBuf, data: PathBuf, lib: Arc<Library> }
fn env() -> Env {
    let tmp = tempfile::Builder::new().prefix("suplik").tempdir().unwrap();
    let base = fs::canonicalize(tmp.path()).unwrap();
    let (root, data) = (base.join("foto"), base.join("data"));
    fs::create_dir_all(&root).unwrap();
    let lib = open(&data, &root);
    Env { _tmp: tmp, root, data, lib }
}
fn open(data: &Path, root: &Path) -> Arc<Library> {
    let lib = suplik::open(data, "/nowhere").unwrap();
    lib.db().set("folders", &[root.to_str().unwrap()]).unwrap();
    lib.db().set("min_size", &0).unwrap();
    lib
}
fn id(l: &Library, name: &str) -> i64 { l.db().list(&Filter { text: name.into(), ..Default::default() }).unwrap()[0].0 }
fn version(l: &Library, id: i64) -> String { serde_json::to_value(l.ui().details(&[id]).unwrap()).unwrap()[0]["v"].as_str().unwrap().into() }
/// The third part of the version, which is what the window puts into the address.
fn quarters(l: &Library, id: i64) -> u8 { version(l, id).split('-').nth(2).map_or(0, |t| t.parse().unwrap()) }
fn click(l: &Library, id: i64) { assert_eq!(api::call(l, "turn", serde_json::json!({ "id": id, "n": 1 })).unwrap()["n"], 1) }
impl Env {
    fn get(&self, kind: &str, id: i64, by: u8) -> thumbs::Answer { let a = thumbs::serve(&self.lib, &self.data.join("thumbs"), &format!("/{kind}/{id}/{by}")); assert_eq!(a.status, 200); a }
}

#[test]
fn every_orientation_turns_right() {
    for big in [true, false] {
        for o in 1..=8 {
            let b = with(&[segment(0xe1, &exif(o.into(), big))]);
            assert_eq!(shown(&b), expected(o, 0));
            for by in 0..4 {
                let t = turn::jpeg(&b, by).unwrap();
                assert_eq!(shown(&t), expected(o, by), "{o} by {by}");
                assert_eq!(t.len(), b.len());
                assert!(t.iter().zip(&b).filter(|(a, b)| a != b).count() <= 1); // nothing but the orientation
            }
        }
    }
}
#[test]
fn jpeg_with_missing_broken_or_double_exif() {
    let xmp = segment(0xe1, b"http://ns.adobe.com/xap/1.0/\0<x/>");
    let far = { let mut e = exif(6, true); e[10..14].copy_from_slice(&[0xff; 4]); e };
    let mut long = exif(6, true); long[14..16].copy_from_slice(&[0xff, 0xff]); // says it has 65535 entries
    let cases: Vec<(&str, Vec<u8>, u8)> = vec![
        ("none", with(&[]), 1), ("only XMP", with(std::slice::from_ref(&xmp)), 1),
        ("empty", with(&[segment(0xe1, b"Exif\0\0")]), 1), ("nonsense", with(&[segment(0xe1, b"Exif\0\0nonsense")]), 1), ("points outside", with(&[segment(0xe1, &far)]), 1),
        ("orientation 0", with(&[segment(0xe1, &exif(0, false))]), 1), ("too many entries", with(&[segment(0xe1, &long)]), 6),
        ("XMP first", with(&[xmp.clone(), segment(0xe1, &exif(8, true))]), 8), ("two", with(&[segment(0xe1, &exif(6, true)), xmp.clone(), segment(0xe1, &exif(3, false))]), 6),
        ("padding", with(&[vec![0xff, 0xff], segment(0xe1, &exif(5, true))]), 5),
    ];
    let dir = tempfile::tempdir().unwrap();
    for (name, b, o) in cases {
        let p = dir.path().join("a.jpg");
        fs::write(&p, &b).unwrap();
        assert_eq!(turn::of_jpeg(&p), Some(o), "{name}");
        for by in 1..4 {
            let t = turn::jpeg(&b, by).unwrap();
            fs::write(&p, &t).unwrap();
            assert_eq!(turn::of_jpeg(&p), Some(turn::orientation(o, by)), "{name}");
            if name != "too many entries" { assert_eq!(shown(&t), expected(o, by), "{name} by {by}") }
            assert_eq!(count(&t, b"Exif\0\0"), 1, "{name}");
            assert_eq!(count(&t, b"http://ns"), count(&b, b"http://ns"), "{name}");
            assert_eq!(image::load_from_memory(&t).unwrap(), image::load_from_memory(&b).unwrap(), "{name}"); // lossless
        }
    }
    assert!(turn::jpeg(b"\x89PNG", 1).is_none() && turn::jpeg(b"", 1).is_none());
    // Whatever is cut off or damaged, nothing panics.
    let b = with(&[segment(0xe1, &exif(6, true)), segment(0xe1, &exif(3, false))]);
    for n in 0..200 { let _ = turn::jpeg(&b[..n], 1); let mut c = b.clone(); c[n] ^= 0xff; let _ = turn::jpeg(&c, 1); }
}
#[test]
fn every_format_turns_and_the_file_stays() {
    let e = env();
    let files = [("a.jpg", with(&[segment(0xe1, &exif(7, true))]), 7), ("b.png", save(&picture(), ImageFormat::Png), 1), ("c.webp", save(&picture(), ImageFormat::WebP), 1),
        ("d.bmp", save(&picture(), ImageFormat::Bmp), 1), ("e.gif", save(&picture(), ImageFormat::Gif), 1), ("f.tiff", save(&picture(), ImageFormat::Tiff), 1), ("really-png.jpg", save(&picture(), ImageFormat::Png), 1)];
    for (n, b, _) in &files { fs::write(e.root.join(n), b).unwrap() }
    e.lib.scan().unwrap();
    for (n, b, o) in &files {
        let id = id(&e.lib, n);
        for clicks in 0..5 {
            let by = clicks % 4;
            assert_eq!(quarters(&e.lib, id), by, "{n}");
            for kind in ["thumb", "full"] { assert_eq!(shown(&e.get(kind, id, by).body), expected(*o, by), "{n} {kind} by {by}") }
            click(&e.lib, id);
        }
        assert_eq!(&fs::read(e.root.join(n)).unwrap(), b);
    }
    for bad in ["/thumb/1/4", "/thumb/1/-1", "/full/1/x"] { assert_eq!(thumbs::serve(&e.lib, &e.data, bad).status, 404) }
}
/// Browsers do not agree on the orientation in WebP, so the window always gets one that is already turned.
#[test]
fn webp_with_orientation() {
    let e = env();
    let plain = save(&picture(), ImageFormat::WebP); // “RIFF” size “WEBP” and one VP8L chunk
    let chunk = |name: &[u8], body: &[u8]| [name, &(body.len() as u32).to_le_bytes(), body, &vec![0; body.len() % 2]].concat();
    let body = [&b"WEBP"[..], &chunk(b"VP8X", &[8, 0, 0, 0, 95, 0, 0, 63, 0, 0]), &plain[12..], &chunk(b"EXIF", &exif(6, true)[6..])].concat();
    fs::write(e.root.join("a.webp"), chunk(b"RIFF", &body)).unwrap();
    e.lib.scan().unwrap();
    let id = id(&e.lib, "a.webp");
    for by in 0..4 { for kind in ["thumb", "full"] { assert_eq!(shown(&e.get(kind, id, by).body), expected(6, by), "{kind} by {by}") } }
}
#[test]
fn transparency_and_animation_survive() {
    let clear = RgbaImage::from_fn(30, 20, |x, _| Rgba([200, 0, 0, if x < 15 { 0 } else { 255 }]));
    for f in [ImageFormat::Png, ImageFormat::WebP] {
        let (mime, b) = turn::pixels(&save(&clear.clone().into(), f), 1, 1).unwrap();
        let img = image::load_from_memory(&b).unwrap().to_rgba8();
        assert_eq!((mime, img.dimensions(), img.get_pixel(5, 2)[3], img.get_pixel(5, 27)[3]), ("image/png", (20, 30), 0, 255));
    }
    let mut gif = vec![];
    {
        let mut e = image::codecs::gif::GifEncoder::new(&mut gif);
        e.set_repeat(image::codecs::gif::Repeat::Infinite).unwrap();
        for by in 0..3 { let mut p = picture(); for _ in 0..by * 2 { p = p.rotate90() } e.encode_frame(Frame::from_parts(p.into_rgba8(), 0, 0, Delay::from_numer_denom_ms(120, 1))).unwrap() }
    }
    let (mime, b) = turn::pixels(&gif, 1, 1).unwrap();
    let frames = image::codecs::gif::GifDecoder::new(Cursor::new(&b)).unwrap().into_frames().collect_frames().unwrap();
    assert_eq!((mime, frames.len(), frames[1].delay().numer_denom_ms().0), ("image/gif", 3, 120));
    assert_eq!(look(&frames[0].buffer().clone().into()), expected(1, 1));
    assert_eq!(look(&frames[1].buffer().clone().into()), expected(1, 3));
}
#[test]
fn turn_belongs_to_the_photo() {
    let e = env();
    let p = e.root.join("a.jpg");
    fs::write(&p, with(&[])).unwrap();
    fs::write(e.root.join("b.png"), save(&picture(), ImageFormat::Png)).unwrap();
    e.lib.scan().unwrap();
    let (a, b) = (id(&e.lib, "a.jpg"), id(&e.lib, "b.png"));
    let straight = version(&e.lib, a);
    e.get("thumb", a, 0);
    click(&e.lib, a);
    assert_eq!(version(&e.lib, a), format!("{straight}-1"));
    assert_eq!(quarters(&e.lib, b), 0);
    // moved and renamed
    fs::create_dir(e.root.join("Album")).unwrap();
    fs::rename(&p, e.root.join("Album/jinak.jpg")).unwrap();
    e.lib.scan().unwrap();
    assert_eq!((id(&e.lib, "jinak"), quarters(&e.lib, a)), (a, 1));
    // to the trash and back
    let bin = e.data.join("bin.jpg");
    e.lib.remove(&[a], |f| fs::rename(&f[0], &bin).unwrap()).unwrap();
    fs::rename(&bin, &p).unwrap();
    e.lib.scan().unwrap();
    assert_eq!((id(&e.lib, "a.jpg"), quarters(&e.lib, a)), (a, 1));
    // changed by another program: still the same photo, like with tags
    fs::write(&p, with(&[segment(0xfe, b"edited")])).unwrap();
    e.lib.scan().unwrap();
    assert_eq!((id(&e.lib, "a.jpg"), quarters(&e.lib, a)), (a, 1));
    assert!(!version(&e.lib, a).starts_with(&straight));
    // restart
    let lib = open(&e.data, &e.root);
    assert_eq!(quarters(&lib, a), 1);
    assert_eq!(lib.db().turn(999, 1).unwrap().n, 0);
}
#[test]
fn undo_goes_step_by_step() {
    let e = env();
    fs::write(e.root.join("a.jpg"), with(&[])).unwrap();
    e.lib.scan().unwrap();
    let a = id(&e.lib, "a.jpg");
    click(&e.lib, a);
    e.lib.db().add_tag(&[a], "Moře").unwrap();
    click(&e.lib, a);
    let steps: Vec<u8> = (0..4).map(|_| { e.lib.db().undo().unwrap(); quarters(&e.lib, a) }).collect();
    assert_eq!(steps, [1, 1, 0, 0]);
    // clicks at once from several threads all count
    std::thread::scope(|s| for _ in 0..7 { s.spawn(|| click(&e.lib, a)); });
    assert_eq!(quarters(&e.lib, a), 3);
}
#[test]
fn cleaning_copies_keeps_the_turn() {
    let e = env();
    let same = with(&[]);
    for n in ["1.jpg", "2.jpg", "3.jpg"] { fs::write(e.root.join(n), &same).unwrap() }
    e.lib.scan().unwrap();
    e.lib.find_copies().unwrap();
    let (one, two, three) = (id(&e.lib, "1.jpg"), id(&e.lib, "2.jpg"), id(&e.lib, "3.jpg"));
    let turn = e.lib.copies.groups();
    click(&e.lib, two);
    e.lib.find_copies().unwrap();
    assert_ne!(turn, e.lib.copies.groups()); // the page with duplicates shows it turned too
    let clean = |keep, drop| e.lib.clean(&[suplik::duplicates::Plan { keep: vec![keep], drop: vec![drop] }], |f| for f in f { fs::remove_file(f).unwrap() }).unwrap();
    assert_eq!(clean(one, two).removed, [two]);
    assert_eq!(quarters(&e.lib, one), 1); // had none of its own
    click(&e.lib, three);
    click(&e.lib, three);
    assert_eq!(clean(three, one).removed, [one]);
    assert_eq!(quarters(&e.lib, three), 2); // had its own
    e.lib.db().undo().unwrap();
    assert_eq!(quarters(&e.lib, three), 2);
}
#[test]
fn cloud_only_photo_is_not_read() {
    let e = env();
    let p = e.root.join("cloud.jpg"); // not there: any attempt to read it would show
    let id = e.lib.db().apply(&[suplik::db::Rec { path: p.to_str().unwrap().into(), size: 999, mtime: 5, offline: true, meta: None }]).unwrap()[0];
    click(&e.lib, id);
    assert_eq!(quarters(&e.lib, id), 1);
    assert_eq!(thumbs::serve(&e.lib, &e.data, &format!("/thumb/{id}/1")).status, 404);
}
/// A database exactly as version 1.0.0 creates it, and one from a build that already knew positions.
#[test]
fn older_databases_learn_to_turn() {
    for positions in [false, true] {
        let e = env();
        let data = e.data.join("old");
        fs::create_dir_all(&data).unwrap();
        {
            let c = rusqlite::Connection::open(data.join("suplik.db")).unwrap();
            c.execute_batch(include_str!("data/schema-1.0.0.sql")).unwrap();
            if positions { c.execute_batch("ALTER TABLE photos ADD COLUMN lat REAL; ALTER TABLE photos ADD COLUMN lon REAL; ALTER TABLE photos ADD COLUMN gps INTEGER NOT NULL DEFAULT 0;").unwrap() }
            c.execute_batch("INSERT INTO photos(id,path,key,name,search,size,mtime,offline,sort) VALUES(7,'/x/a.jpg','/x/a.jpg','a.jpg','a.jpg',10,20,0,1);
                INSERT INTO tags VALUES(3,'Babička','babicka',1); INSERT INTO photo_tags VALUES(7,3);").unwrap();
        }
        for start in 0..3 {
            let lib = suplik::open(&data, "/nowhere").unwrap();
            assert_eq!(id(&lib, "babicka"), 7);
            assert_eq!(quarters(&lib, 7), start);
            click(&lib, 7);
            assert_eq!(quarters(&lib, 7), start + 1); // read through another connection
        }
    }
}
