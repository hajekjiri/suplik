//! Street tiles against a local fake server; the real one is never asked from tests.
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};
use suplik::streets::{Streets, valid};
use tiny_http::{Header, Response, Server};

type Seen = (String, Vec<(String, String)>);
#[derive(Default)]
struct Fake { seen: Mutex<Vec<Seen>>, broken: AtomicBool, slow: AtomicBool, now: AtomicUsize, most: AtomicUsize, edition: AtomicUsize }
impl Fake {
    fn tiles(&self) -> usize { self.seen.lock().unwrap().iter().filter(|s| s.0.ends_with(".pbf")).count() }
}
fn gzip(b: &[u8]) -> Vec<u8> { let mut e = flate2::write::GzEncoder::new(vec![], Default::default()); e.write_all(b).unwrap(); e.finish().unwrap() }
fn fake() -> (Arc<Fake>, String) {
    let server = Arc::new(Server::http("127.0.0.1:0").unwrap());
    let (fake, base) = (Arc::new(Fake::default()), format!("http://{}", server.server_addr()));
    for _ in 0..8 {
        let (server, fake, base) = (server.clone(), fake.clone(), base.clone());
        std::thread::spawn(move || for req in server.incoming_requests() {
            let url = req.url().to_string();
            fake.seen.lock().unwrap().push((url.clone(), req.headers().iter().map(|h| (h.field.to_string().to_lowercase(), h.value.to_string())).collect()));
            let header = |k: &str, v: &str| Header::from_bytes(k, v).unwrap();
            let r = if fake.broken.load(SeqCst) { Response::from_data("no").with_status_code(503) }
            else if url == "/planet" {
                Response::from_data(format!(r#"{{"tiles":["{base}/e{}/{{z}}/{{x}}/{{y}}.pbf"]}}"#, fake.edition.load(SeqCst))).with_header(header("content-type", "application/json"))
            } else {
                fake.most.fetch_max(fake.now.fetch_add(1, SeqCst) + 1, SeqCst);
                if fake.slow.load(SeqCst) { std::thread::sleep(Duration::from_millis(150)) }
                fake.now.fetch_sub(1, SeqCst);
                let pbf = header("content-type", "application/vnd.mapbox-vector-tile");
                match &*url.rsplit("/").next().unwrap().replace(".pbf", "") {
                    "1" => Response::from_data("<html>").with_header(header("content-type", "text/html")),
                    "2" => Response::from_data(vec![7; 5 << 20]).with_header(pbf),
                    "3" => Response::from_data(gzip(&vec![0; 30 << 20])).with_header(pbf).with_header(header("content-encoding", "gzip")),
                    "4" => Response::from_data(&gzip(b"cut short")[..12]).with_header(pbf),
                    "5" => Response::from_data("").with_status_code(302).with_header(header("location", "/e0/9/9/9.pbf")),
                    _ => Response::from_data(gzip(url.as_bytes())).with_header(pbf).with_header(header("content-encoding", "gzip")),
                }
            };
            let _ = req.respond(r);
        });
    }
    (fake, base)
}
fn dir() -> (tempfile::TempDir, PathBuf) { let d = tempfile::tempdir().unwrap(); let p = d.path().join("streets"); (d, p) }
fn files(d: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(d).into_iter().flatten().flatten().flat_map(|e| if e.path().is_dir() { files(&e.path()) } else { vec![e.path()] }).filter(|p| p.extension().is_some_and(|e| e == "pbf")).collect()
}

#[test]
fn downloads_once_and_says_nothing_about_the_user() {
    let ((fake, base), (_d, dir)) = (fake(), dir());
    let s = Streets::with(dir.clone(), &base, 1 << 20);
    s.want(vec![(9, 8, 7)]);
    assert_eq!(s.tile((9, 8, 7)).unwrap(), b"/e0/9/8/7.pbf");
    s.want(vec![]);
    assert_eq!(s.tile((9, 8, 7)).unwrap(), b"/e0/9/8/7.pbf"); // from disk, although nobody waits for the network
    assert_eq!(Streets::with(dir, &base, 1 << 20).tile((9, 8, 7)).unwrap(), b"/e0/9/8/7.pbf"); // also after a restart
    let seen = fake.seen.lock().unwrap();
    assert_eq!(seen.iter().map(|s| &*s.0).collect::<Vec<_>>(), ["/planet", "/e0/9/8/7.pbf"]);
    for (_, headers) in &*seen {
        for (k, v) in headers { match &**k { "user-agent" => assert_eq!(v, concat!("Suplik/", env!("CARGO_PKG_VERSION"))), "host" | "accept" | "accept-encoding" | "connection" => {} other => panic!("unexpected header {other}: {v}") } }
    }
}
#[test]
fn refuses_tiles_that_do_not_exist() {
    let ((fake, base), (_d, dir)) = (fake(), dir());
    let s = Streets::with(dir, &base, 1 << 20);
    for t in [(15, 0, 0), (3, 8, 0), (3, 0, 8), (0, 1, 0), (255, 0, 0)] { assert!(!valid(t)); s.want(vec![t]); assert!(s.tile(t).is_err()) }
    assert!(valid((14, 16383, 16383)) && valid((0, 0, 0)));
    assert!(serde_json::from_str::<(u8, u32, u32)>(r#"[9,"../..",1]"#).is_err());
    assert!(fake.seen.lock().unwrap().is_empty());
}
#[test]
fn bad_answers_are_not_kept() {
    for y in 1..=5 {
        let ((fake, base), (_d, dir)) = (fake(), dir());
        let s = Streets::with(dir.clone(), &base, 100 << 20);
        s.want(vec![(9, 9, y)]);
        assert_eq!(s.tile((9, 9, y)).unwrap_err(), "OFFLINE", "{y}");
        assert!(files(&dir).is_empty(), "{y}");
        assert_eq!(fake.tiles(), 1); // a redirect is not followed
    }
}
#[test]
fn rests_after_a_failure_and_uses_what_it_has() {
    let ((fake, base), (_d, dir)) = (fake(), dir());
    let s = Streets::with(dir.clone(), &base, 1 << 20);
    s.want(vec![(9, 0, 0)]);
    s.tile((9, 0, 0)).unwrap();
    // The stored tile gets too old: with internet it would be replaced, without it is still better than nothing.
    let day: u64 = std::fs::read_dir(&dir).unwrap().flatten().find_map(|e| e.file_name().to_str()?.parse().ok()).unwrap();
    std::fs::rename(dir.join(day.to_string()), dir.join((day - 100).to_string())).unwrap();
    fake.broken.store(true, SeqCst);
    s.want(vec![(9, 0, 0), (9, 0, 9)]);
    assert_eq!(s.tile((9, 0, 0)).unwrap(), b"/e0/9/0/0.pbf");
    let before = fake.seen.lock().unwrap().len();
    for _ in 0..20 { assert_eq!(s.tile((9, 0, 9)).unwrap_err(), "OFFLINE") }
    assert_eq!(fake.seen.lock().unwrap().len(), before); // no more questions for a while
}
#[test]
fn downloads_four_at_a_time_and_drops_what_nobody_wants() {
    let ((fake, base), (_d, dir)) = (fake(), dir());
    fake.slow.store(true, SeqCst);
    let s = Streets::with(dir, &base, 1 << 20);
    let all: Vec<_> = (0..24).map(|x| (9, x, 0)).collect();
    s.want(all.clone());
    let late = std::thread::scope(|scope| {
        let jobs: Vec<_> = all.iter().map(|t| scope.spawn(|| s.tile(*t))).collect();
        let t = Instant::now();
        while fake.tiles() < 4 { assert!(t.elapsed() < Duration::from_secs(10)); std::thread::sleep(Duration::from_millis(5)) }
        s.want(vec![(9, 23, 0)]);
        jobs.into_iter().map(|j| j.join().unwrap()).filter(|r| r.as_ref().is_err_and(|e| e == "LATE")).count()
    });
    assert!(late >= 19, "{late}");
    assert!(fake.tiles() <= 6);
    assert!(fake.most.load(SeqCst) <= 4);
    assert!(s.tile((9, 23, 0)).is_ok());
}
#[test]
fn removes_the_longest_unused() {
    let ((_fake, base), (_d, dir)) = (fake(), dir());
    let one = gzip(b"/e0/9/10/0.pbf").len() as u64;
    let s = Streets::with(dir.clone(), &base, one * 10);
    let age = |x: u32, secs| { let f = files(&dir).into_iter().find(|f| f.ends_with(format!("{x}-0.pbf"))).unwrap(); std::fs::File::options().write(true).open(f).unwrap().set_modified(SystemTime::now() - Duration::from_secs(secs)).unwrap() };
    for x in 10..20 { s.want(vec![(9, x, 0)]); s.tile((9, x, 0)).unwrap(); age(x, 1000 - u64::from(x)) }
    s.tile((9, 10, 0)).unwrap(); // looked at again, so it is not the oldest any more
    s.want(vec![(9, 20, 0)]);
    s.tile((9, 20, 0)).unwrap();
    let left: Vec<_> = files(&dir).iter().map(|f| f.file_name().unwrap().to_str().unwrap().to_string()).collect();
    assert_eq!(left.len(), 9, "{left:?}");
    assert!(left.contains(&"10-0.pbf".into()) && left.contains(&"20-0.pbf".into()) && !left.contains(&"11-0.pbf".into()));
}
