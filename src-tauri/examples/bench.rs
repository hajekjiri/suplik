//! Benchmark: SUPLIK_DATA=/empty/dir cargo run --release --example bench -- /dir/with/photos
use rayon::prelude::*;
use std::time::Instant;
use suplik::{db::Filter, thumbs};
fn main() {
    let dir = std::env::args().nth(1).unwrap();
    let data = std::path::PathBuf::from(std::env::var("SUPLIK_DATA").unwrap());
    let lib = suplik::open(&data, "").unwrap();
    lib.db().set("folders", &[dir]).unwrap();
    let t = Instant::now();
    let time = |what: &str, t: Instant| println!("{what}: {:.0} ms", t.elapsed().as_secs_f64() * 1e3);
    lib.scan().unwrap(); time("first scan", t);
    let t = Instant::now(); lib.find_copies().unwrap(); time("duplicates, first time or after a restart", t);
    let t = Instant::now(); lib.regroup().unwrap(); time("duplicates again", t);
    let t = Instant::now(); let n = suplik::api::call(&lib, "copies", serde_json::json!({})).unwrap().to_string().len(); time(&format!("list of {:?}, {} kB", lib.copies.counts(), n / 1000), t);
    let t = Instant::now(); lib.scan().unwrap(); time("rescan without changes", t);
    let t = Instant::now(); let ids: Vec<i64> = lib.db().list(&Filter::default()).unwrap().iter().map(|r| r.0).collect(); time(&format!("list of {} photos", ids.len()), t);
    let t = Instant::now(); lib.db().overview().unwrap(); time("tag and suggestion overview", t);
    let t = Instant::now(); lib.db().list(&Filter { text: "split".into(), ..Default::default() }).unwrap(); time("search", t);
    let t = Instant::now(); lib.db().add_tag(&ids, "Vše").unwrap(); time("tag all photos", t);
    let dir = data.join("thumbs");
    let t = Instant::now(); for id in &ids[..100] { thumbs::serve(&lib, &dir, &format!("/thumb/{id}")); } time("100 new thumbnails, one thread", t);
    let t = Instant::now(); ids[100..200].par_iter().for_each(|id| { thumbs::serve(&lib, &dir, &format!("/thumb/{id}")); }); time("100 new thumbnails, all threads", t);
    let t = Instant::now(); for id in &ids[..20] { thumbs::serve(&lib, &data.join("thumbs"), &format!("/thumb/{id}")); } time("20 cached thumbnails", t);
}
