//! Zkouška převodu: cargo run --release --example convert -- SLOŽKA_VÝSTUPU SOUBOR…  Vypíše čas, datum a místo.
use std::{path::Path, time::Instant};
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    for f in &a[1..] {
        let p = Path::new(f);
        let m = suplik::meta::read(p);
        for size in [480, 2560] {
            let t = Instant::now();
            let r = suplik::thumbs::make(p, size);
            let ms = t.elapsed().as_millis();
            let Some(b) = r else { println!("{f} {size}: NEJDE"); continue };
            let i = image::load_from_memory(&b).unwrap();
            println!("{} {size}: {}x{} {ms} ms {:?}", p.file_name().unwrap().display(), i.width(), i.height(), m);
            std::fs::write(Path::new(&a[0]).join(format!("{}-{size}.jpg", p.file_name().unwrap().display())), b).unwrap();
        }
        if let Some(b) = Some(Instant::now()).and_then(|t| suplik::thumbs::own_heif(p, 1).map(|_| t.elapsed().as_millis())) { println!("   vlastní dekodér, jedno vlákno: {b} ms") }
    }
}
