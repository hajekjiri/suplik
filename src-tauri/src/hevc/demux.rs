//! Reads just enough of an MP4 or MOV file: where the HEVC pictures and the AAC sound lie and when to show them.
//! The files are not trusted: every length is checked and every table has a limit.
use std::io::{Read, Seek, SeekFrom};

/// The tables of an hour at 240 pictures a second have about 15 MB.
const MAX_MOOV: u64 = 64 << 20;
const MAX_SAMPLES: usize = 1_500_000;
const MAX_SAMPLE: u32 = 32 << 20;

#[derive(Clone, Copy, Debug)]
pub struct Sample { pub at: u64, pub size: u32, pub time: i64, pub sync: bool }
/// Samples are in decoding order, `time` says when to show them, counted from the start of the movie in 1/`scale` s.
pub struct Track { pub scale: u32, pub samples: Vec<Sample> }
impl Track {
    /// When the first and the last sample are shown.
    pub fn span(&self) -> (i64, i64) { self.samples.iter().fold((i64::MAX, i64::MIN), |(a, b), s| (a.min(s.time), b.max(s.time))) }
}
/// Which colours the numbers mean, in codes of H.273. From the “colr” box; the stream itself may say it too.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Colour { pub primaries: u8, pub transfer: u8, pub matrix: u8, pub full: bool }
pub struct Video { pub track: Track, pub quarter_turns: u8, pub length_size: usize, pub sets: Vec<Vec<u8>>, pub colour: Option<Colour> }
pub struct Audio { pub track: Track, pub channels: u16, pub config: Vec<u8> }
pub struct Movie { pub seconds: f64, pub video: Video, pub audio: Option<Audio> }

pub fn read(f: &mut (impl Read + Seek)) -> Result<Movie, String> {
    let moov = moov(f).ok_or("not an MP4 or MOV file")?;
    let scale = find(&moov, b"mvhd").and_then(|b| u32_at(b, if b.first()? == &1 { 20 } else { 12 })).filter(|s| *s > 0).ok_or("no movie header")?;
    let (mut video, mut audio, mut other_sound) = (None, None, false);
    for (_, trak) in boxes(&moov).filter(|(k, _)| *k == b"trak") {
        let mdia = find(trak, b"mdia").unwrap_or_default();
        match find(mdia, b"hdlr").and_then(|b| b.get(8..12)) {
            Some(b"vide") if video.is_none() => video = Some(video_track(trak, mdia, scale)?),
            Some(b"soun") if audio.is_none() => match sound_track(trak, mdia, scale) { Some(a) => audio = Some(a), None => other_sound = true },
            _ => {}
        }
    }
    let video = video.ok_or("no picture")?;
    // Silence without a word would be worse than another player.
    if audio.is_none() && other_sound { return Err("unsupported sound".into()) }
    // The last sample lasts as long as the others do on average.
    let end = |t: &Track| {
        let (a, b) = t.span();
        (b as f64 + if t.samples.len() > 1 { (b - a) as f64 / (t.samples.len() - 1) as f64 } else { 0.0 }) / f64::from(t.scale)
    };
    let seconds = end(&video.track).max(audio.as_ref().map_or(0.0, |a| end(&a.track)));
    if !(seconds > 0.0 && seconds < 864_000.0) { return Err("impossible length".into()) }
    Ok(Movie { seconds, video, audio })
}

fn moov(f: &mut (impl Read + Seek)) -> Option<Vec<u8>> {
    let len = f.seek(SeekFrom::End(0)).ok()?;
    let mut at = 0u64;
    for _ in 0..1000 {
        let mut h = [0; 16];
        f.seek(SeekFrom::Start(at)).ok()?;
        f.read_exact(&mut h[..8]).ok()?;
        let (mut size, mut head) = (u64::from(u32::from_be_bytes(h[..4].try_into().ok()?)), 8);
        if size == 1 { f.read_exact(&mut h[8..]).ok()?; size = u64::from_be_bytes(h[8..].try_into().ok()?); head = 16 }
        if size == 0 { size = len - at }
        if size < head || at.checked_add(size)? > len { return None }
        if &h[4..8] == b"moov" {
            if size > MAX_MOOV { return None }
            let mut b = vec![0; (size - head) as usize];
            f.read_exact(&mut b).ok()?;
            return Some(b);
        }
        at += size;
    }
    None
}

fn boxes(mut b: &[u8]) -> impl Iterator<Item = (&[u8; 4], &[u8])> {
    std::iter::from_fn(move || {
        let size = u32_at(b, 0)? as usize;
        let kind: &[u8; 4] = b.get(4..8)?.try_into().ok()?;
        let size = if size == 0 { b.len() } else { size };
        let body = b.get(8..size)?;
        b = &b[size..];
        Some((kind, body))
    })
}
fn find<'a>(b: &'a [u8], kind: &[u8; 4]) -> Option<&'a [u8]> { boxes(b).find(|(k, _)| *k == kind).map(|(_, b)| b) }
fn u16_at(b: &[u8], i: usize) -> Option<u16> { Some(u16::from_be_bytes(b.get(i..i + 2)?.try_into().ok()?)) }
fn u32_at(b: &[u8], i: usize) -> Option<u32> { Some(u32::from_be_bytes(b.get(i..i.checked_add(4)?)?.try_into().ok()?)) }
fn u64_at(b: &[u8], i: usize) -> Option<u64> { Some(u64::from_be_bytes(b.get(i..i.checked_add(8)?)?.try_into().ok()?)) }
/// Rows of a table: a count at `at`, then rows of `N` bytes.
fn rows<const N: usize>(b: &[u8], at: usize) -> impl Iterator<Item = &[u8; N]> {
    let n = u32_at(b, at).unwrap_or(0) as usize;
    b.get(at + 4..).unwrap_or_default().as_chunks::<N>().0.iter().take(n)
}

fn video_track(trak: &[u8], mdia: &[u8], movie_scale: u32) -> Result<Video, String> {
    let stbl = find(mdia, b"minf").and_then(|b| find(b, b"stbl")).ok_or("no tables")?;
    let (_, entry) = find(stbl, b"stsd").and_then(|b| boxes(b.get(8..)?).next()).filter(|(k, _)| matches!(*k, b"hvc1" | b"hev1")).ok_or("not HEVC")?;
    let extra = entry.get(78..).ok_or("broken description")?;
    let hvcc = find(extra, b"hvcC").filter(|b| b.len() >= 23).ok_or("no decoder settings")?;
    let (mut sets, mut at) = (vec![], 23);
    for _ in 0..hvcc[22] {
        let n = u16_at(hvcc, at + 1).ok_or("broken decoder settings")?;
        at += 3;
        for _ in 0..n {
            let len = usize::from(u16_at(hvcc, at).ok_or("broken decoder settings")?);
            sets.push(hvcc.get(at + 2..at + 2 + len).ok_or("broken decoder settings")?.to_vec());
            at += 2 + len;
        }
    }
    let colour = find(extra, b"colr").and_then(|b| {
        let code = |i| u16_at(b, i).map(|v| v as u8);
        matches!(b.get(..4)?, b"nclx" | b"nclc").then_some(Colour { primaries: code(4)?, transfer: code(6)?, matrix: code(8)?, full: b.starts_with(b"nclx") && b.get(10).is_some_and(|f| f & 0x80 != 0) })
    });
    Ok(Video { quarter_turns: turns(trak), length_size: usize::from(hvcc[21] & 3) + 1, sets, colour, track: track(trak, mdia, stbl, movie_scale)? })
}
/// How many times to turn the picture clockwise by 90°.
fn turns(trak: &[u8]) -> u8 {
    let Some(h) = find(trak, b"tkhd") else { return 0 };
    let at = if h.first() == Some(&1) { 52 } else { 40 };
    let m = |i: usize| u32_at(h, at + i * 4).unwrap_or(0) as i32;
    match (m(0).signum(), m(1).signum(), m(3).signum(), m(4).signum()) { (0, 1, -1, 0) => 1, (-1, 0, 0, -1) => 2, (0, -1, 1, 0) => 3, _ => 0 }
}

fn sound_track(trak: &[u8], mdia: &[u8], movie_scale: u32) -> Option<Audio> {
    let stbl = find(mdia, b"minf").and_then(|b| find(b, b"stbl"))?;
    let (_, entry) = find(stbl, b"stsd").and_then(|b| boxes(b.get(8..)?).next()).filter(|(k, _)| *k == b"mp4a")?;
    // QuickTime has longer descriptions and hides the settings one level deeper.
    let extra = entry.get(match u16_at(entry, 8)? { 1 => 44, 2 => 64, _ => 28 }..)?;
    let esds = find(extra, b"esds").or_else(|| find(find(extra, b"wave")?, b"esds"))?;
    let config = aac_config(esds.get(4..)?)?;
    // The coded number of channels; the description often just says 2.
    let channels = match (config[1] >> 3) & 15 { 7 => 8, n @ 1..=6 => n.into(), _ => return None };
    Some(Audio { channels, config: config.to_vec(), track: track(trak, mdia, stbl, movie_scale).ok()? })
}
/// Digs the AudioSpecificConfig out of nested descriptors.
fn aac_config(mut b: &[u8]) -> Option<&[u8]> {
    loop {
        let (tag, mut len, mut i) = (*b.first()?, 0usize, 1);
        loop {
            let c = *b.get(i)?;
            (i, len) = (i + 1, (len << 7) | usize::from(c & 127));
            if c & 128 == 0 { break }
            if i > 4 { return None }
        }
        let body = b.get(i..)?;
        b = match tag {
            3 => { let f = *body.get(2)?; body.get(3 + if f & 128 != 0 { 2 } else { 0 } + if f & 64 != 0 { usize::from(*body.get(3)?) + 1 } else { 0 } + if f & 32 != 0 { 2 } else { 0 }..)? }
            4 => { if *body.first()? != 0x40 { return None } body.get(13..)? } // 0x40 is AAC
            5 => return body.get(..len).filter(|c| (2..=64).contains(&c.len())),
            _ => return None,
        };
    }
}

fn track(trak: &[u8], mdia: &[u8], stbl: &[u8], movie_scale: u32) -> Result<Track, String> {
    let scale = find(mdia, b"mdhd").and_then(|b| u32_at(b, if b.first()? == &1 { 20 } else { 12 })).filter(|s| *s > 0).ok_or("no media header")?;
    let table = |k| find(stbl, k).unwrap_or_default();
    let stsz = table(b"stsz");
    let (same, count) = (u32_at(stsz, 4).unwrap_or(0), u32_at(stsz, 8).unwrap_or(0) as usize);
    // Also the case of a fragmented file, whose tables are elsewhere.
    if count == 0 || count > MAX_SAMPLES || same == 0 && stsz.len() < 12 + count * 4 { return Err("no usable table of samples".into()) }
    let size = |i: usize| if same > 0 { same } else { u32_at(stsz, 12 + i * 4).unwrap_or(0) };
    let mut samples = Vec::with_capacity(count);

    // Chunks: the same number of samples per chunk holds until the next row.
    let (stco, co64) = (table(b"stco"), table(b"co64"));
    let chunk = |i: usize| if stco.is_empty() { u64_at(co64, 8 + i * 8) } else { u32_at(stco, 8 + i * 4).map(u64::from) };
    let chunks = u32_at(if stco.is_empty() { co64 } else { stco }, 4).unwrap_or(0) as usize;
    let mut runs = rows::<12>(table(b"stsc"), 4).map(|r| (u32_at(r, 0).unwrap_or(0) as usize, u32_at(r, 4).unwrap_or(0))).peekable();
    let mut per = 0;
    'all: for c in 0..chunks {
        while let Some((_, n)) = runs.next_if(|(first, _)| *first <= c + 1) { per = n }
        let mut at = chunk(c).ok_or("broken table of chunks")?;
        for _ in 0..per {
            if samples.len() == count { break 'all }
            let size = size(samples.len());
            if size > MAX_SAMPLE { return Err("a sample is too large".into()) }
            samples.push(Sample { at, size, time: 0, sync: true });
            at = at.checked_add(size.into()).ok_or("broken table of chunks")?;
        }
    }
    if samples.is_empty() { return Err("no samples".into()) }

    let (mut time, mut i) = (0i64, 0);
    'times: for r in rows::<8>(table(b"stts"), 4) {
        for _ in 0..u32_at(r, 0).unwrap_or(0) {
            let Some(s) = samples.get_mut(i) else { break 'times };
            s.time = time;
            time += i64::from(u32_at(r, 4).unwrap_or(0));
            i += 1;
        }
    }
    if i < samples.len() { return Err("samples without a time".into()) }
    i = 0;
    'shifts: for r in rows::<8>(table(b"ctts"), 4) {
        for _ in 0..u32_at(r, 0).unwrap_or(0) {
            let Some(s) = samples.get_mut(i) else { break 'shifts };
            s.time += i64::from(u32_at(r, 4).unwrap_or(0) as i32); // MOV allows negative ones
            i += 1;
        }
    }
    if let Some(stss) = find(stbl, b"stss") {
        for s in &mut samples { s.sync = false }
        for r in rows::<4>(stss, 4) { if let Some(s) = (u32::from_be_bytes(*r) as usize).checked_sub(1).and_then(|i| samples.get_mut(i)) { s.sync = true } }
    }

    // Edits: a gap at the start, then one stretch of the track. Anything richer is left to a real player.
    let elst = find(trak, b"edts").and_then(|b| find(b, b"elst")).unwrap_or_default();
    let edits: Vec<(i64, i64)> = if elst.first() == Some(&1) {
        rows::<20>(elst, 4).map(|r| (u64_at(r, 0).unwrap_or(0) as i64, u64_at(r, 8).unwrap_or(0) as i64)).collect()
    } else {
        rows::<12>(elst, 4).map(|r| (u32_at(r, 0).unwrap_or(0).into(), (u32_at(r, 4).unwrap_or(0) as i32).into())).collect()
    };
    let gaps = edits.iter().take_while(|e| e.1 < 0).count();
    if edits.len() > gaps + 1 { return Err("cut in more places".into()) }
    let convert = |t: i64| (i128::from(t) * i128::from(scale) / i128::from(movie_scale)).clamp(0, 1 << 60) as i64;
    let gap = convert(edits[..gaps].iter().fold(0, |a, e| a.saturating_add(e.0)));
    let (from, until) = edits.get(gaps).map_or((0, i64::MAX), |(len, at)| (*at, if *len > 0 { gap + convert(*len) } else { i64::MAX }));
    if !(0..1 << 60).contains(&from) { return Err("broken edits".into()) }
    for s in &mut samples { s.time = s.time - from + gap }
    // Pictures after the cut may still be needed to decode others, but nothing after the last shown one.
    let last = samples.iter().rposition(|s| s.time < until).ok_or("nothing to show")?;
    samples.truncate(last + 1);
    Ok(Track { scale, samples })
}
