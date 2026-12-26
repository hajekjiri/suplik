//! An H.264 encoder made of the ffmpeg program, so that the conversion can be tried where the one of Windows is not. For development only.
use std::io::{Read, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use suplik::hevc::{Encoder, Packet, Shape};

struct Ffmpeg { child: Child, input: Option<ChildStdin>, units: Receiver<Vec<u8>>, times: std::collections::VecDeque<i64> }
pub fn encoder(s: Shape) -> Result<Box<dyn Encoder>, String> {
    let mut child = Command::new("ffmpeg").args(["-v", "error", "-f", "rawvideo", "-pix_fmt", "nv12", "-s", &format!("{}x{}", s.w, s.h), "-r", &s.fps.to_string(), "-i", "-", "-c:v", "libx264", "-preset", "ultrafast", "-tune", "zerolatency", "-g", "45", "-x264-params", "aud=1", "-flush_packets", "1", "-f", "h264", "-"])
        .stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().map_err(|e| e.to_string())?;
    let (input, mut out, (tx, units)) = (child.stdin.take(), child.stdout.take().unwrap(), channel());
    std::thread::spawn(move || {
        let (mut all, mut part) = (vec![], vec![0; 1 << 16]);
        while let Ok(n @ 1..) = out.read(&mut part) {
            all.extend_from_slice(&part[..n]);
            // Every picture starts with a delimiter.
            while let Some(end) = all.windows(5).skip(1).position(|w| w == [0, 0, 0, 1, 9]) { let _ = tx.send(all.drain(..=end).collect()); }
        }
        if !all.is_empty() { let _ = tx.send(all); }
    });
    Ok(Box::new(Ffmpeg { child, input, units, times: Default::default() }))
}
impl Ffmpeg {
    fn packet(&mut self, data: Vec<u8>) -> Packet {
        let key = data.windows(4).any(|w| w[..3] == [0, 0, 1] && w[3] & 31 == 5);
        Packet { time: self.times.pop_front().unwrap_or(0), key, data }
    }
}
impl Encoder for Ffmpeg {
    fn encode(&mut self, nv12: &[u8], time: i64) -> Result<Vec<Packet>, String> {
        // SUPLIK_SLOW=45 pretends a slow computer: so many milliseconds for each picture.
        if let Some(ms) = std::env::var("SUPLIK_SLOW").ok().and_then(|s| s.parse().ok()) { std::thread::sleep(std::time::Duration::from_millis(ms)) }
        self.times.push_back(time);
        self.input.as_mut().ok_or("closed")?.write_all(nv12).map_err(|e| e.to_string())?;
        let ready: Vec<_> = self.units.try_iter().collect();
        Ok(ready.into_iter().map(|d| self.packet(d)).collect())
    }
    fn finish(&mut self) -> Result<Vec<Packet>, String> {
        self.input = None;
        let rest: Vec<_> = self.units.iter().collect();
        Ok(rest.into_iter().map(|d| self.packet(d)).collect())
    }
}
impl Drop for Ffmpeg { fn drop(&mut self) { self.input = None; let _ = self.child.kill(); let _ = self.child.wait(); } }
