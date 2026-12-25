//! Měření rychlosti: SUPLIK_DATA=/prázdná/složka cargo run --release --example bench -- /složka/s/fotkami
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
    lib.scan().unwrap(); time("první průchod", t);
    let t = Instant::now(); lib.scan().unwrap(); time("opakovaný průchod beze změn", t);
    let t = Instant::now(); let ids: Vec<i64> = lib.db().list(&Filter::default()).unwrap().iter().map(|r| r.0).collect(); time(&format!("seznam {} fotek", ids.len()), t);
    let t = Instant::now(); lib.db().overview().unwrap(); time("přehled štítků a návrhů", t);
    let t = Instant::now(); lib.db().list(&Filter { text: "split".into(), ..Default::default() }).unwrap(); time("hledání", t);
    let t = Instant::now(); lib.db().add_tag(&ids, "Vše").unwrap(); time("štítek všem fotkám", t);
    let dir = data.join("nahledy");
    let t = Instant::now(); for id in &ids[..100] { thumbs::serve(&lib, &dir, &format!("/thumb/{id}")); } time("100 nových náhledů, jedno vlákno", t);
    let t = Instant::now(); ids[100..200].par_iter().for_each(|id| { thumbs::serve(&lib, &dir, &format!("/thumb/{id}")); }); time("100 nových náhledů, všechna vlákna", t);
    let t = Instant::now(); for id in &ids[..20] { thumbs::serve(&lib, &data.join("nahledy"), &format!("/thumb/{id}")); } time("20 náhledů z cache", t);
}
