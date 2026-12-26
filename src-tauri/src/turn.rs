//! Turning a photo by quarters, always only in what the window gets; the file on disk stays as it is.
//! A JPEG keeps its pixels and only says it is oriented differently, which is lossless and instant at any size.
use image::codecs::{gif::{GifDecoder, GifEncoder, Repeat}, jpeg::JpegEncoder, png::{CompressionType, FilterType, PngEncoder}};
use image::metadata::{LoopCount, Orientation};
use image::{AnimationDecoder, DynamicImage, Frame, ImageDecoder, ImageEncoder, ImageFormat, ImageReader};
use std::fs::File;
use std::io::{Cursor, Read};
use std::path::Path;

/// EXIF orientation after `by` more quarters clockwise. Mirrored photos go round in a ring of their own.
pub fn orientation(from: u8, by: u8) -> u8 {
    let ring = if [2, 7, 4, 5].contains(&from) { [2, 7, 4, 5] } else { [1, 6, 3, 8] };
    let at = ring.iter().position(|o| *o == from).unwrap_or(0);
    ring[(at + usize::from(by)) % 4]
}

// ---- JPEG ----
/// Segments before the picture itself, each as its marker, start and end. Stops at the first thing that makes no sense.
fn segments(b: &[u8]) -> Vec<(u8, usize, usize)> {
    let (mut out, mut at) = (vec![], 2);
    while let Some(&[0xff, marker, hi, lo]) = b.get(at..at + 4) {
        if marker == 0xff { at += 1; continue } // padding
        let end = at + 2 + usize::from(u16::from_be_bytes([hi, lo]));
        if !(0xc0..=0xfe).contains(&marker) || (0xd0..=0xda).contains(&marker) || end < at + 4 || end > b.len() { break }
        out.push((marker, at, end));
        at = end;
    }
    out
}
fn is_jpeg(b: &[u8]) -> bool { b.starts_with(&[0xff, 0xd8, 0xff]) }
fn is_exif(b: &[u8], &(marker, from, to): &(u8, usize, usize)) -> bool { marker == 0xe1 && b[from + 4..to].starts_with(b"Exif\0\0") }
/// Where in the TIFF block the orientation is written, whether in big endian, and what it says.
fn find(t: &[u8]) -> Option<(usize, bool, u8)> {
    let big = match t.get(..4)? { b"MM\0*" => true, b"II*\0" => false, _ => return None };
    let short = |at: usize| { let b = [*t.get(at)?, *t.get(at.checked_add(1)?)?]; Some(if big { u16::from_be_bytes(b) } else { u16::from_le_bytes(b) }) };
    let (a, b) = (usize::from(short(4)?), usize::from(short(6)?));
    let list = if big { a << 16 | b } else { b << 16 | a };
    let entry = (0..usize::from(short(list)?)).map(|i| list + 2 + i * 12).find(|e| short(*e) == Some(0x112))?;
    if short(entry + 2) != Some(3) { return None }
    let value = short(entry + 8)?;
    Some((entry + 8, big, if (1..=8).contains(&value) { value as u8 } else { 1 }))
}
/// Orientation of a JPEG the way browsers read it: from the first EXIF, even when the rest of it is broken. `None` if it is not a JPEG.
pub fn of_jpeg(p: &Path) -> Option<u8> {
    let mut b = vec![];
    File::open(p).ok()?.take(256 << 10).read_to_end(&mut b).ok()?;
    if !is_jpeg(&b) { return None }
    let first = segments(&b).into_iter().find(|s| is_exif(&b, s));
    Some(first.and_then(|(_, from, to)| find(&b[from + 10..to])).map_or(1, |f| f.2))
}
/// The same JPEG that says it is turned by `by` more quarters. `None` if it is not a JPEG.
pub fn jpeg(b: &[u8], by: u8) -> Option<Vec<u8>> {
    if !is_jpeg(b) { return None }
    let all = segments(b);
    let exifs: Vec<_> = all.iter().filter(|s| is_exif(b, s)).collect();
    let known = exifs.first().and_then(|s| find(&b[s.1 + 10..s.2]));
    let mut out = Vec::with_capacity(b.len() + 36);
    let mut at = 0;
    if known.is_none() {
        // Without a usable EXIF put in one that says nothing else. JFIF has to stay first.
        at = all.iter().take_while(|s| s.0 == 0xe0).last().map_or(2, |s| s.2);
        out.extend_from_slice(&b[..at]);
        out.extend_from_slice(&[0xff, 0xe1, 0, 34]);
        out.extend_from_slice(b"Exif\0\0MM\0*\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0");
        out.extend_from_slice(&[orientation(1, by), 0, 0, 0, 0, 0, 0]);
    }
    // One EXIF is enough, so that two cannot say different things.
    for s in &exifs[usize::from(known.is_some())..] {
        out.extend_from_slice(&b[at..s.1]);
        at = s.2;
    }
    out.extend_from_slice(&b[at..]);
    if let Some((value, big, was)) = known {
        let (value, new) = (exifs[0].1 + 10 + value, u16::from(orientation(was, by)));
        out[value..value + 2].copy_from_slice(&if big { new.to_be_bytes() } else { new.to_le_bytes() });
    }
    Some(out)
}

// ---- other formats ----
/// Longer animations would take seconds to turn, so only their first frame is shown.
const ANIMATION: u64 = 60_000_000;
/// Decodes, turns and encodes again: photos as JPEG, everything lossless or transparent as PNG, animated GIF as GIF.
/// `exif` is what the file itself says about its orientation. An animated WebP stops at its first frame.
pub fn pixels(b: &[u8], exif: u8, by: u8) -> Option<(&'static str, Vec<u8>)> {
    let turn = Orientation::from_exif(orientation(exif, by))?;
    let reader = ImageReader::new(Cursor::new(b)).with_guessed_format().ok()?;
    let format = reader.format()?;
    if format == ImageFormat::Gif && let Some(gif) = animation(b, turn) { return Some(("image/gif", gif)) }
    let mut decoder = reader.into_decoder().ok()?;
    let profile = decoder.icc_profile().ok().flatten();
    encode(DynamicImage::from_decoder(decoder).ok()?, turn, profile, format != ImageFormat::WebP)
}
pub fn encode(mut img: DynamicImage, turn: Orientation, profile: Option<Vec<u8>>, lossless: bool) -> Option<(&'static str, Vec<u8>)> {
    img.apply_orientation(turn);
    let mut out = vec![];
    let clear = img.color().has_alpha() && img.to_rgba8().pixels().any(|p| p[3] < 255);
    if lossless || clear {
        let mut e = PngEncoder::new_with_quality(&mut out, CompressionType::Fast, FilterType::Adaptive);
        if let Some(p) = profile { let _ = e.set_icc_profile(p); }
        img.write_with_encoder(e).ok()?;
        return Some(("image/png", out));
    }
    let mut e = JpegEncoder::new_with_quality(&mut out, 92);
    if let Some(p) = profile { let _ = e.set_icc_profile(p); }
    e.encode_image(&img.into_rgb8()).ok()?;
    Some(("image/jpeg", out))
}
fn animation(b: &[u8], turn: Orientation) -> Option<Vec<u8>> {
    let decoder = GifDecoder::new(Cursor::new(b)).ok()?;
    let (w, h) = decoder.dimensions();
    let repeat = match decoder.loop_count() { LoopCount::Infinite => Repeat::Infinite, LoopCount::Finite(n) => Repeat::Finite(n.get().try_into().unwrap_or(u16::MAX)) };
    let (mut out, mut n, mut left) = (vec![], 0, ANIMATION);
    let mut e = GifEncoder::new_with_speed(&mut out, 10);
    e.set_repeat(repeat).ok()?;
    for f in decoder.into_frames() {
        let Ok(f) = f else { break }; // browsers play a damaged file up to the damage too
        left = left.checked_sub(u64::from(w) * u64::from(h))?;
        let delay = f.delay();
        let mut img = DynamicImage::from(f.into_buffer());
        img.apply_orientation(turn);
        e.encode_frame(Frame::from_parts(img.into_rgba8(), 0, 0, delay)).ok()?;
        n += 1;
    }
    drop(e);
    (n > 1).then_some(out)
}
