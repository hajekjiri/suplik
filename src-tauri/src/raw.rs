//! Fotoaparáty ukládají do souboru RAW i hotový náhled v JPEG. Ten stačí najít, žádný kodek není potřeba.
use exif::{Exif, Reader};

/// Rozměry souvislého JPEG od začátku dat; bezeztrátový JPEG se surovými daty snímače se nepočítá.
fn jpeg_size(b: &[u8]) -> Option<(u32, u32)> {
    let mut i = 2;
    while i + 9 < b.len() {
        if b[i] != 0xff { return None }
        match b[i + 1] {
            0xff => { i += 1; continue }
            0xc0..=0xc2 => return Some((u16::from_be_bytes([b[i + 7], b[i + 8]]).into(), u16::from_be_bytes([b[i + 5], b[i + 6]]).into())),
            0xc3 | 0xc5..=0xc7 | 0xc9..=0xcf | 0xda | 0xd9 => return None,
            _ => i += 2 + usize::from(u16::from_be_bytes([b[i + 2], b[i + 3]])),
        }
    }
    None
}
/// Největší náhled v souboru i s jeho delší stranou.
pub fn preview(b: &[u8]) -> Option<(&[u8], u32)> {
    let mut best: Option<(&[u8], u32, u64)> = None;
    let mut at = 0;
    while let Some(i) = b.get(at..)?.windows(3).position(|w| w == [0xff, 0xd8, 0xff]) {
        at += i;
        if let Some((w, h)) = jpeg_size(&b[at..]) {
            let area = u64::from(w) * u64::from(h);
            if best.is_none_or(|x| area > x.2) { best = Some((&b[at..], w.max(h), area)) }
        }
        at += 3;
    }
    best.map(|x| (x.0, x.1))
}
/// Údaje o snímku: přímo z RAW, nebo aspoň z náhledu uvnitř.
pub fn exif(mut b: Vec<u8>) -> Option<Exif> {
    // ORF a RW2 jsou TIFF s vlastním podpisem na začátku.
    if b.len() > 8 && (b.starts_with(b"IIRO") || b.starts_with(b"IIRS") || b.starts_with(b"IIU\0")) { b[2..4].copy_from_slice(&[42, 0]) }
    if (b.starts_with(b"II*\0") || b.starts_with(b"MM\0*")) && let Ok(e) = Reader::new().read_raw(b.clone()) { return Some(e) }
    let i = b.windows(4).position(|w| w == [0xff, 0xd8, 0xff, 0xe1])?;
    Reader::new().read_from_container(&mut std::io::Cursor::new(&b[i..])).ok()
}
