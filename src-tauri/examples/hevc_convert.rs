//! Converts an HEVC video the way the player does, stores it and says how fast it was; outside Windows with ffmpeg from PATH.
//! cargo run --release --example hevc_convert -- video.mov out.mp4 [from second]
use std::{io::Write, path::Path, time::Instant};
use suplik::hevc::{Sessions, system_encoder};
#[path = "../tests/ffmpeg/mod.rs"]
mod ffmpeg;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [video, out, rest @ ..] = &args[..] else { panic!("usage: hevc_convert VIDEO OUT [FROM]") };
    let (from, began) = (rest.first().map_or(0.0, |s| s.parse().unwrap()), Instant::now());
    let sessions = Sessions::new(system_encoder().or(Some(ffmpeg::encoder)));
    let answer = sessions.open(Path::new(video), from).unwrap();
    let mut file = std::fs::File::create(out).unwrap();
    let (mut first, mut bytes, mut pieces) = (None, 0, 0);
    loop {
        let piece = sessions.next(answer["session"].as_u64().unwrap()).unwrap();
        if piece.is_empty() { break }
        (bytes, pieces) = (bytes + piece.len(), pieces + 1);
        // The header comes first, the first pictures after it.
        if pieces == 2 { first = Some(began.elapsed()) }
        file.write_all(&piece).unwrap();
    }
    let (took, seconds) = (began.elapsed().as_secs_f64(), answer["seconds"].as_f64().unwrap() - from);
    println!("{}: {seconds:.1} s of video in {took:.1} s, {:.1}x real time, first pictures after {:.0} ms, {:.1} Mb/s", Path::new(video).file_name().unwrap().display(), seconds / took, first.unwrap_or_default().as_secs_f64() * 1000.0, bytes as f64 * 8e-6 / seconds);
    let t = Instant::now();
    let still = suplik::hevc::still(Path::new(video)).expect("no still");
    println!("still {}x{} in {:.0} ms", still.width(), still.height(), t.elapsed().as_secs_f64() * 1000.0);
}
