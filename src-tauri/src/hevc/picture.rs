//! From a decoded picture to what the H.264 encoder takes: at most about 1440p, upright, 8 bits, ordinary colours.
use super::demux::Colour;
use rayon::prelude::*;
use rust_h265::{Frame, PixelData};

/// NV12: brightness, then colour differences of 2×2 points, in BT.709 limited range.
pub struct Picture { pub w: usize, pub h: usize, pub data: Vec<u8> }
/// Larger pictures are halved (4K becomes Full HD), a window does not show more and it saves a lot of work.
const LARGEST: usize = 2560 * 1440;

pub struct Converter { table: Option<Table>, turns: u8, depth: u8 }
impl Converter {
    pub fn new(colour: Colour, depth: u8, turns: u8) -> Self { Self { table: Table::new(colour, depth), turns, depth } }
    /// `None` for formats phones do not make.
    pub fn convert(&self, f: &Frame) -> Option<Picture> {
        if f.chroma_format_idc != 1 || f.bit_depth != self.depth { return None }
        let (w, h) = (f.width as usize, f.height as usize);
        // The encoder of Windows takes at most 4096×2304, which matters for tall videos.
        let tall = if self.turns % 2 == 1 { w } else { h };
        let by = (1..=4).find(|n| w / n * (h / n) <= LARGEST && tall / n <= 2304)?;
        let (tw, th) = ((w / by) & !1, (h / by) & !1);
        if tw < 32 || th < 32 { return None }
        let y = shrink(&f.y, w, tw, th, by)?;
        let u = shrink(&f.u, w.div_ceil(2), tw / 2, th / 2, by)?;
        let v = shrink(&f.v, w.div_ceil(2), tw / 2, th / 2, by)?;
        let mut luma = vec![0u8; tw * th];
        let mut chroma = vec![0u8; tw * th / 2];
        let down = self.depth - 8;
        luma.par_chunks_mut(tw * 32).zip(chroma.par_chunks_mut(tw * 16)).enumerate().for_each(|(i, (l, c))| {
            let (l0, c0) = (i * tw * 32, i * tw * 8);
            let (y, u, v) = (&y[l0..l0 + l.len()], &u[c0..c0 + c.len() / 2], &v[c0..c0 + c.len() / 2]);
            match &self.table {
                Some(t) => for ((l, c), ((y, u), v)) in l.chunks_exact_mut(tw * 2).zip(c.chunks_exact_mut(tw)).zip(y.chunks_exact(tw * 2).zip(u.chunks_exact(tw / 2)).zip(v.chunks_exact(tw / 2))) { t.rows(l, c, y, u, v, tw) },
                None => {
                    let round = (1u16 << down) >> 1;
                    let to8 = |s: u16| ((s + round) >> down).min(255) as u8;
                    for (d, s) in l.iter_mut().zip(y) { *d = to8(*s) }
                    for (d, (u, v)) in c.as_chunks_mut::<2>().0.iter_mut().zip(u.iter().zip(v)) { *d = [to8(*u), to8(*v)] }
                }
            }
        });
        let (w, h) = if self.turns % 2 == 1 { (th, tw) } else { (tw, th) };
        if self.turns > 0 { luma = turn::<1>(&luma, tw, th, self.turns); chroma = turn::<2>(&chroma, tw / 2, th / 2, self.turns) }
        luma.extend_from_slice(&chroma);
        Some(Picture { w, h, data: luma })
    }
}
/// Averages squares of `by`×`by` points; samples keep their bit depth.
fn shrink(p: &PixelData, from: usize, w: usize, h: usize, by: usize) -> Option<Vec<u16>> {
    fn go<T: Copy + Into<u32> + Sync>(s: &[T], from: usize, w: usize, h: usize, by: usize) -> Option<Vec<u16>> {
        if w * by > from || s.len() < from * h * by { return None }
        let mut out = vec![0u16; w * h];
        out.par_chunks_mut(w * 16).enumerate().for_each(|(i, part)| for (j, row) in part.chunks_exact_mut(w).enumerate() {
            let line = |k: usize| &s[((i * 16 + j) * by + k) * from..][..w * by];
            match by {
                1 => for (d, s) in row.iter_mut().zip(line(0)) { *d = (*s).into() as u16 },
                2 => for (d, (a, b)) in row.iter_mut().zip(line(0).as_chunks::<2>().0.iter().zip(line(1).as_chunks::<2>().0)) { *d = ((a[0].into() + a[1].into() + b[0].into() + b[1].into() + 2) >> 2) as u16 },
                _ => for (x, d) in row.iter_mut().enumerate() { *d = ((0..by).flat_map(|k| &line(k)[x * by..][..by]).map(|s| (*s).into()).sum::<u32>() / (by * by) as u32) as u16 },
            }
        });
        Some(out)
    }
    match p { PixelData::U8(s) => go(s, from, w, h, by), PixelData::U16(s) => go(s, from, w, h, by) }
}
/// Turns a plane clockwise; a point has `N` bytes. Works in squares, so that it does not jump over the whole memory.
fn turn<const N: usize>(s: &[u8], w: usize, h: usize, turns: u8) -> Vec<u8> {
    let (s, mut out) = (s.as_chunks::<N>().0, vec![0u8; s.len()]);
    let d = out.as_chunks_mut::<N>().0;
    if turns == 2 { for (d, s) in d.iter_mut().zip(s.iter().rev()) { *d = *s } return out }
    for by in (0..w).step_by(32) { for bx in (0..h).step_by(32) {
        for y in by..(by + 32).min(w) { for x in bx..(bx + 32).min(h) {
            d[y * h + x] = if turns == 1 { s[(h - 1 - x) * w + y] } else { s[x * w + w - 1 - y] };
        } }
    } }
    out
}

// ---------- colours ----------
const NY: usize = 65;
const NC: usize = 33;
/// Any colours to BT.709 as a table of a few points; those between them are interpolated.
struct Table { points: Vec<[f32; 4]>, y: f32, c: f32 }
type Rgb = [f32; 3];
impl Table {
    /// `None` when nothing has to change but the number of bits.
    fn new(c: Colour, depth: u8) -> Option<Self> {
        if c.matrix == 1 && !c.full && !matches!(c.primaries, 9 | 12) && !matches!(c.transfer, 16 | 18) { return None }
        let max = ((1u32 << depth) - 1) as f32;
        let unit = (1u32 << (depth - 8)) as f32;
        let mut points = Vec::with_capacity(NC * NC * NY);
        for u in 0..NC { for v in 0..NC { for y in 0..NY {
            let code = |i: usize, n: usize| i as f32 / (n - 1) as f32 * max;
            let (y, u, v) = (code(y, NY), code(u, NC), code(v, NC));
            let (y, u, v) = if c.full { (y / max, (u - 128.0 * unit) / max, (v - 128.0 * unit) / max) } else { ((y / unit - 16.0) / 219.0, (u / unit - 128.0) / 224.0, (v / unit - 128.0) / 224.0) };
            let [y, u, v] = to_yuv(ordinary(to_rgb([y, u, v], c.matrix), c));
            points.push([16.0 + 219.0 * y, 128.0 + 224.0 * u, 128.0 + 224.0 * v, 0.0]);
        } } }
        Some(Self { points, y: (NY - 1) as f32 / max, c: (NC - 1) as f32 / max })
    }
    /// Two rows of brightness and one of colour differences at once.
    fn rows(&self, l: &mut [u8], c: &mut [u8], y: &[u16], u: &[u16], v: &[u16], w: usize) {
        let place = |s: f32, by: f32, n: usize| { let p = s * by; let i = (p as usize).min(n - 2); (i, (p - i as f32).min(1.0)) };
        let (l0, l1) = l.split_at_mut(w);
        let (y0, y1) = y.split_at(w);
        for (x, c) in c.as_chunks_mut::<2>().0.iter_mut().enumerate() {
            let ((ui, uf), (vi, vf)) = (place(u[x].into(), self.c, NC), place(v[x].into(), self.c, NC));
            let line = |du: usize, dv: usize| { let i = ((ui + du) * NC + vi + dv) * NY; &self.points[i..i + NY] };
            let lines = [(line(0, 0), (1.0 - uf) * (1.0 - vf)), (line(0, 1), (1.0 - uf) * vf), (line(1, 0), uf * (1.0 - vf)), (line(1, 1), uf * vf)];
            let at = |s: f32, k: usize| { let (i, f) = place(s, self.y, NY); lines.iter().map(|(p, m)| (p[i][k] * (1.0 - f) + p[i + 1][k] * f) * m).sum::<f32>() };
            let ys = [y0[2 * x], y0[2 * x + 1], y1[2 * x], y1[2 * x + 1]].map(f32::from);
            l0[2 * x] = (at(ys[0], 0) + 0.5) as u8; l0[2 * x + 1] = (at(ys[1], 0) + 0.5) as u8;
            l1[2 * x] = (at(ys[2], 0) + 0.5) as u8; l1[2 * x + 1] = (at(ys[3], 0) + 0.5) as u8;
            let mean = ys.iter().sum::<f32>() / 4.0;
            *c = [(at(mean, 1) + 0.5) as u8, (at(mean, 2) + 0.5) as u8];
        }
    }
}
/// Weights of red and blue in brightness.
fn weights(matrix: u8) -> (f32, f32) { match matrix { 9 | 10 => (0.2627, 0.0593), 5 | 6 => (0.299, 0.114), _ => (0.2126, 0.0722) } }
fn to_rgb([y, u, v]: Rgb, matrix: u8) -> Rgb {
    let (kr, kb) = weights(matrix);
    let (r, b) = (y + 2.0 * (1.0 - kr) * v, y + 2.0 * (1.0 - kb) * u);
    [r, (y - kr * r - kb * b) / (1.0 - kr - kb), b].map(|c| c.clamp(0.0, 1.0))
}
fn to_yuv([r, g, b]: Rgb) -> Rgb {
    let (kr, kb) = weights(1);
    let y = kr * r + (1.0 - kr - kb) * g + kb * b;
    [y, (b - y) / (2.0 * (1.0 - kb)), (r - y) / (2.0 * (1.0 - kr))]
}
/// White of ordinary videos inside an HDR one, in cd/m²; and the brightest light that is kept apart.
const WHITE: f32 = 203.0;
const PEAK: f32 = 1000.0;
/// Colours of an ordinary screen. Light of HDR stays as it is up to 60 % and above that it is pressed together, so that skies do not burn out.
fn ordinary(rgb: Rgb, c: Colour) -> Rgb {
    let hdr = matches!(c.transfer, 16 | 18);
    if !hdr && !matches!(c.primaries, 9 | 12) { return rgb }
    let light = match c.transfer {
        18 => {
            let scene = rgb.map(|e| if e <= 0.5 { e * e / 3.0 } else { (((e - 0.559_910_7) / 0.178_832_77).exp() + 0.284_668_92) / 12.0 });
            let y = 0.2627 * scene[0] + 0.6780 * scene[1] + 0.0593 * scene[2];
            scene.map(|e| e * y.max(1e-6).powf(0.2) * PEAK / WHITE)
        }
        16 => rgb.map(|e| { let p = e.powf(1.0 / 78.84375); ((p - 0.835_937_5).max(0.0) / (18.851_563 - 18.6875 * p)).powf(1.0 / 0.159_301_76) * 10_000.0 / WHITE }),
        _ => rgb.map(|e| e.powf(2.2)),
    };
    let m: [Rgb; 3] = match c.primaries {
        9 => [[1.6605, -0.5876, -0.0728], [-0.1246, 1.1329, -0.0083], [-0.0182, -0.1006, 1.1187]],
        12 => [[1.2249, -0.2247, 0.0], [-0.0420, 1.0419, 0.0], [-0.0197, -0.0786, 1.0979]],
        _ => [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
    };
    let mut out = m.map(|r| (r[0] * light[0] + r[1] * light[1] + r[2] * light[2]).max(0.0));
    if hdr {
        const KNEE: f32 = 0.6;
        let top = out.iter().copied().fold(0.0, f32::max).min(PEAK / WHITE);
        if top > KNEE {
            let (d, most) = ((top - KNEE) / (1.0 - KNEE), (PEAK / WHITE - KNEE) / (1.0 - KNEE));
            let pressed = KNEE + (1.0 - KNEE) * d * (1.0 + d / (most * most)) / (1.0 + d);
            out = out.map(|e| e * pressed / top);
        }
    }
    out.map(|e| e.min(1.0).powf(1.0 / 2.2))
}

/// For the still in the grid.
pub fn to_image(p: &Picture) -> Option<image::RgbImage> {
    let (y, uv) = p.data.split_at(p.w * p.h);
    let mut out = image::RgbImage::new(p.w as u32, p.h as u32);
    for (x, y0, px) in out.enumerate_pixels_mut() {
        let (x, r) = (x as usize, y0 as usize);
        let i = r / 2 * p.w + (x & !1);
        let c = to_rgb([(f32::from(*y.get(r * p.w + x)?) - 16.0) / 219.0, (f32::from(*uv.get(i)?) - 128.0) / 224.0, (f32::from(*uv.get(i + 1)?) - 128.0) / 224.0], 1);
        px.0 = c.map(|c| (c * 255.0 + 0.5) as u8);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn plain(y: f32, c: Colour) -> f32 { ordinary([y; 3], c)[0] }
    #[test]
    fn hdr_is_neither_dull_nor_burnt() {
        let hlg = Colour { primaries: 9, transfer: 18, matrix: 9, full: false };
        let pq = Colour { transfer: 16, ..hlg };
        assert!((0.88..0.95).contains(&plain(0.75, hlg)), "{}", plain(0.75, hlg)); // white of paper
        assert!((0.88..0.95).contains(&plain(0.58, pq)), "{}", plain(0.58, pq));
        for c in [hlg, pq] {
            assert!(plain(0.0, c) < 0.01);
            assert!((0..100).all(|i| plain(i as f32 / 100.0, c) <= plain((i + 1) as f32 / 100.0, c) + 1e-4));
        }
        assert!((plain(1.0, hlg) - 1.0).abs() < 0.01);
    }
    #[test]
    fn turns() {
        // 1 2 3        4 1
        // 4 5 6   ->   5 2
        //              6 3
        assert_eq!(turn::<1>(&[1, 2, 3, 4, 5, 6], 3, 2, 1), [4, 1, 5, 2, 6, 3]);
        assert_eq!(turn::<1>(&[1, 2, 3, 4, 5, 6], 3, 2, 2), [6, 5, 4, 3, 2, 1]);
        assert_eq!(turn::<1>(&[1, 2, 3, 4, 5, 6], 3, 2, 3), [3, 6, 2, 5, 1, 4]);
        assert_eq!(turn::<2>(&[1, 2, 3, 4], 1, 2, 1), [3, 4, 1, 2]);
    }
}
