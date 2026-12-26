//! Data inside a photo (EXIF): when and where it was taken and how it is rotated.
use crate::video;
use exif::{Exif, In, Reader, Tag, Value};
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::Path;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Meta { pub taken: Option<i64>, pub place: String, pub video: Option<video::Info> }

const MONTHS: [&str; 12] = ["Leden", "Únor", "Březen", "Duben", "Květen", "Červen", "Červenec", "Srpen", "Září", "Říjen", "Listopad", "Prosinec"];

fn exif(path: &Path) -> Option<Exif> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    let file = File::open(path).ok()?;
    match &*ext {
        "jpg" | "jpeg" | "jfif" | "png" | "webp" | "heic" | "heif" | "avif" => Reader::new().read_from_container(&mut BufReader::new(file)).ok(),
        // RAW and TIFF can be tens of MB; the metadata is usually near the start, so a piece is enough.
        "tif" | "tiff" | "dng" | "cr2" | "nef" | "arw" | "orf" | "rw2" | "raf" | "cr3" => {
            let mut head = Vec::new();
            file.take(2 << 20).read_to_end(&mut head).ok()?;
            crate::raw::exif(head)
        }
        _ => None,
    }
}
pub fn read(path: &Path) -> Meta {
    if crate::rules::has_video_ext(path) {
        let v = video::read(path);
        let place = v.at.and_then(|(lat, lon)| crate::places::nearest(lat, lon)).unwrap_or_default().to_string();
        return Meta { taken: v.taken, place, video: Some(v) };
    }
    let Some(e) = exif(path) else { return Meta::default() };
    let place = coord(&e, Tag::GPSLatitude, Tag::GPSLatitudeRef, b'S')
        .zip(coord(&e, Tag::GPSLongitude, Tag::GPSLongitudeRef, b'W'))
        .and_then(|(lat, lon)| crate::places::nearest(lat, lon)).unwrap_or_default().to_string();
    let taken = [Tag::DateTimeOriginal, Tag::DateTimeDigitized].iter().find_map(|t| match &e.get_field(*t, In::PRIMARY)?.value {
        Value::Ascii(v) => parse_date(v.first()?),
        _ => None,
    });
    Meta { taken, place, video: None }
}
pub fn orientation(path: &Path) -> u8 { turn(exif(path)) }
pub fn turn(e: Option<Exif>) -> u8 {
    e.and_then(|e| e.get_field(Tag::Orientation, In::PRIMARY)?.value.get_uint(0)).filter(|o| (1..=8).contains(o)).unwrap_or(1) as u8
}
fn coord(e: &Exif, tag: Tag, reference: Tag, negative: u8) -> Option<f64> {
    let Value::Rational(v) = &e.get_field(tag, In::PRIMARY)?.value else { return None };
    if v.len() < 3 { return None }
    let deg = v[0].to_f64() + v[1].to_f64() / 60.0 + v[2].to_f64() / 3600.0;
    let neg = matches!(&e.get_field(reference, In::PRIMARY)?.value, Value::Ascii(r) if r.first().and_then(|r| r.first()) == Some(&negative));
    deg.is_finite().then_some(if neg { -deg } else { deg })
}
pub fn parse_date(b: &[u8]) -> Option<i64> {
    let d = exif::DateTime::from_ascii(b).ok()?;
    let ok = (1950..=2100).contains(&d.year) && (1..=12).contains(&d.month) && (1..=31).contains(&d.day);
    ok.then(|| days(d.year.into(), d.month.into(), d.day.into()) * 86400 + i64::from(d.hour) * 3600 + i64::from(d.minute) * 60 + i64::from(d.second))
}
fn days(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    era * 146097 + yoe * 365 + yoe / 4 - yoe / 100 + (153 * ((m + 9) % 12) + 2) / 5 + d - 1 - 719468
}
/// Year and month as the number YYYYMM.
pub fn year_month(secs: i64) -> i64 {
    let z = secs.div_euclid(86400) + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let mp = (5 * (doe - (365 * yoe + yoe / 4 - yoe / 100)) + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2)) * 100 + m
}
pub fn month_label(secs: i64) -> String {
    let ym = year_month(secs);
    format!("{} {}", MONTHS[(ym % 100 - 1) as usize], ym / 100)
}
#[cfg(test)]
mod tests {
    #[test]
    fn dates() {
        let t = super::parse_date(b"2024:07:14 18:30:05").unwrap();
        assert_eq!(t, 1720981805);
        assert_eq!(super::month_label(t), "Červenec 2024");
        assert_eq!(super::year_month(super::parse_date(b"2023:12:31 23:59:59").unwrap()), 202312);
        assert_eq!(super::year_month(super::parse_date(b"2024:02:29 00:00:00").unwrap()), 202402);
        assert_eq!(super::parse_date(b"0000:00:00 00:00:00"), None);
    }
    #[test]
    fn places() {
        use crate::places::nearest;
        assert_eq!(nearest(50.087, 14.421), Some("Praha"));
        assert_eq!(nearest(50.030, 14.470), Some("Praha")); // edge of the city, not the neighbouring village
        assert_eq!(nearest(50.724, 15.171), Some("Jablonec nad Nisou"));
        assert_eq!(nearest(48.208, 16.372), Some("Vídeň"));
        assert_eq!(nearest(0.0, 0.0), None);
        assert_eq!(nearest(40.0, -40.0), None); // ocean
    }
}
