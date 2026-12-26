//! Writes a fragmented MP4 with H.264 pictures and untouched AAC sound, the form a window can be fed piece by piece.
use super::demux::Audio;

/// Times of pictures are in 1/90000 s.
pub const CLOCK: u32 = 90_000;
/// What the window is told to expect; the exact settings are in the header.
pub fn mime(sound: bool) -> &'static str { if sound { "video/mp4; codecs=\"avc1.640033, mp4a.40.2\"" } else { "video/mp4; codecs=\"avc1.640033\"" } }

/// One compressed picture or piece of sound.
pub struct Piece { pub time: i64, pub length: u32, pub key: bool, pub data: Vec<u8> }

fn atom(kind: &[u8; 4], parts: &[&[u8]]) -> Vec<u8> {
    let len = 8 + parts.iter().map(|p| p.len()).sum::<usize>();
    let mut b = Vec::with_capacity(len);
    b.extend((len as u32).to_be_bytes()); b.extend(kind);
    for p in parts { b.extend(*p) }
    b
}
fn words(w: &[u32]) -> Vec<u8> { w.iter().flat_map(|v| v.to_be_bytes()).collect() }
fn halves(w: &[u16]) -> Vec<u8> { w.iter().flat_map(|v| v.to_be_bytes()).collect() }
const MATRIX: [u32; 9] = [0x10000, 0, 0, 0, 0x10000, 0, 0, 0, 0x4000_0000];

/// Splits a stream with start codes into units.
pub fn units(b: &[u8]) -> impl Iterator<Item = &[u8]> {
    let mut starts = vec![];
    let mut i = 0;
    while i + 3 <= b.len() { if b[i + 2] > 1 { i += 3 } else if b[i..i + 3] == [0, 0, 1] { starts.push(i + 3); i += 3 } else { i += 1 } }
    let ends: Vec<usize> = starts.iter().skip(1).map(|s| s - 3).chain([b.len()]).collect();
    starts.into_iter().zip(ends).map(move |(s, e)| { let u = &b[s..e]; &u[..u.iter().rposition(|x| *x != 0).map_or(0, |p| p + 1)] }).filter(|u| !u.is_empty())
}
/// The same picture with lengths instead of start codes; parameter sets belong to the header.
pub fn with_lengths(b: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(b.len() + 8);
    for u in units(b).filter(|u| !matches!(u[0] & 31, 7..=9)) { out.extend((u.len() as u32).to_be_bytes()); out.extend(u) }
    out
}

/// The header; `first` is a key picture with its parameter sets inside.
pub fn header(w: u16, h: u16, first: &[u8], audio: Option<&Audio>) -> Option<Vec<u8>> {
    let sps = units(first).find(|u| u[0] & 31 == 7).filter(|u| u.len() >= 4)?;
    let pps = units(first).find(|u| u[0] & 31 == 8)?;
    let mut avcc = vec![1, sps[1], sps[2], sps[3], 0xff, 0xe1];
    avcc.extend((sps.len() as u16).to_be_bytes()); avcc.extend(sps); avcc.push(1);
    avcc.extend((pps.len() as u16).to_be_bytes()); avcc.extend(pps);
    if matches!(sps[1], 100 | 110 | 122 | 144) { avcc.extend([0xfd, 0xf8, 0xf8, 0]) } // 4:2:0, 8 bits
    let mut look = halves(&[0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, w, h]);
    look.extend(words(&[0x48_0000, 0x48_0000, 0])); look.extend(halves(&[1])); look.extend([0; 32]); look.extend(halves(&[24, 0xffff]));
    // BT.709: without it small videos would be taken for the colours of old televisions.
    let entry = atom(b"avc1", &[&look, &atom(b"avcC", &[&avcc]), &atom(b"colr", &[b"nclx", &halves(&[1, 1, 1]), &[0]])]);
    let mut traks = trak(1, CLOCK, (w, h), b"vide", &atom(b"vmhd", &[&words(&[1, 0, 0])]), &entry);
    let mut trex = atom(b"trex", &[&words(&[0, 1, 1, 0, 0, 0])]);
    if let Some(a) = audio {
        let d = |tag: u8, body: &[u8]| [&[tag, body.len() as u8][..], body].concat();
        let es = d(3, &[&[0, 2, 0][..], &d(4, &[&[0x40, 0x15, 0, 0, 0][..], &words(&[0, 0]), &d(5, &a.config)].concat()), &d(6, &[2])].concat());
        let mut look = halves(&[0, 0, 0, 1, 0, 0, 0, 0, a.channels, 16, 0, 0]);
        look.extend((if a.track.scale < 65536 { a.track.scale << 16 } else { 0 }).to_be_bytes());
        let entry = atom(b"mp4a", &[&look, &atom(b"esds", &[&words(&[0]), &es])]);
        traks.extend(trak(2, a.track.scale, (0, 0), b"soun", &atom(b"smhd", &[&words(&[0, 0])]), &entry));
        trex.extend(atom(b"trex", &[&words(&[0, 2, 1, 0, 0, 0])]));
    }
    let mvhd = atom(b"mvhd", &[&words(&[0, 0, 0, 1000, 0, 0x10000, 0x0100_0000, 0, 0]), &words(&MATRIX), &words(&[0, 0, 0, 0, 0, 0, 3])]);
    Some([atom(b"ftyp", &[b"iso5", &words(&[0]), b"iso5iso6mp41"]), atom(b"moov", &[&mvhd, &traks, &atom(b"mvex", &[&trex])])].concat())
}
fn trak(id: u32, scale: u32, (w, h): (u16, u16), kind: &[u8; 4], minf: &[u8], entry: &[u8]) -> Vec<u8> {
    let volume = if kind == b"soun" { 0x0100_0000 } else { 0 };
    let tkhd = atom(b"tkhd", &[&words(&[7, 0, 0, id, 0, 0, 0, 0, 0, volume]), &words(&MATRIX), &words(&[u32::from(w) << 16, u32::from(h) << 16])]);
    let dinf = atom(b"dinf", &[&atom(b"dref", &[&words(&[0, 1]), &atom(b"url ", &[&words(&[1])])])]);
    let stbl = atom(b"stbl", &[&atom(b"stsd", &[&words(&[0, 1]), entry]), &atom(b"stts", &[&words(&[0, 0])]), &atom(b"stsc", &[&words(&[0, 0])]), &atom(b"stsz", &[&words(&[0, 0, 0])]), &atom(b"stco", &[&words(&[0, 0])])]);
    let mdia = atom(b"mdia", &[&atom(b"mdhd", &[&words(&[0, 0, 0, scale, 0, 0x55c4_0000])]), &atom(b"hdlr", &[&words(&[0, 0]), kind, &words(&[0, 0, 0]), b"\0"]), &atom(b"minf", &[minf, &dinf, &stbl])]);
    atom(b"trak", &[&tkhd, &mdia])
}

pub fn fragment(number: u32, video: &[Piece], sound: &[Piece]) -> Vec<u8> {
    let tracks: Vec<(u32, &[Piece])> = [(1, video), (2, sound)].into_iter().filter(|t| !t.1.is_empty()).collect();
    let build = |start: u32| {
        let mut at = start;
        let trafs: Vec<u8> = tracks.iter().flat_map(|(id, pieces)| {
            let mut trun = words(&[0x701, pieces.len() as u32, at]); // data offset; length, size and flags of each
            for p in *pieces { trun.extend(words(&[p.length, p.data.len() as u32, if p.key { 0x0200_0000 } else { 0x0101_0000 }])); at += p.data.len() as u32 }
            let tfdt = [&words(&[0x0100_0000])[..], &(pieces[0].time.max(0) as u64).to_be_bytes()].concat();
            atom(b"traf", &[&atom(b"tfhd", &[&words(&[0x02_0000, *id])]), &atom(b"tfdt", &[&tfdt]), &atom(b"trun", &[&trun])])
        }).collect();
        atom(b"moof", &[&atom(b"mfhd", &[&words(&[0, number])]), &trafs])
    };
    let mut out = build(build(0).len() as u32 + 8);
    let data: Vec<&[u8]> = tracks.iter().flat_map(|t| t.1).map(|p| &p.data[..]).collect();
    out.extend(atom(b"mdat", &data));
    out
}
