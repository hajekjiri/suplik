//! Coordinates → town name, and towns for the map, offline. Data: GeoNames (CC BY 4.0).
use std::collections::HashMap;
use std::sync::LazyLock;

struct Place { name: &'static str, lat: f64, lon: f64, people: f64 }

static GRID: LazyLock<HashMap<(i32, i32), Vec<Place>>> = LazyLock::new(|| {
    let mut grid: HashMap<_, Vec<Place>> = HashMap::new();
    for line in include_str!("../data/places.tsv").lines() {
        let mut f = line.split('\t');
        let (Some(name), Some(Ok(lat)), Some(Ok(lon)), Some(Ok(pop))) =
            (f.next(), f.next().map(str::parse::<f64>), f.next().map(str::parse::<f64>), f.next().map(str::parse::<f64>)) else { continue };
        grid.entry((lat.floor() as i32, lon.floor() as i32)).or_default().push(Place { name, lat, lon, people: pop });
    }
    grid
});

pub fn nearest(lat: f64, lon: f64) -> Option<&'static str> {
    let (y, x) = (lat.floor() as i32, lon.floor() as i32);
    let mut best: Option<(f64, &str)> = None;
    for dy in -1..=1 {
        for dx in -1..=1 {
            for p in GRID.get(&(y + dy, x + dx)).into_iter().flatten() {
                let (a, b) = ((p.lat - lat) * 111.2, (p.lon - lon) * 111.2 * lat.to_radians().cos());
                // A big city reaches further from its centre than a village (Prague about 9 km).
                let score = a.hypot(b) - p.people.sqrt() * 0.008;
                if score < 15.0 && best.is_none_or(|(s, _)| score < s) { best = Some((score, p.name)) }
            }
        }
    }
    best.map(|(_, n)| n)
}
/// Is a place inside the box [west, south, east, north]? When west is greater than east, the box crosses the 180° meridian.
pub fn inside([w, s, e, n]: [f64; 4], lat: f64, lon: f64) -> bool {
    lat >= s && lat < n && if w <= e { lon >= w && lon < e } else { lon >= w || lon < e }
}
/// The most populous towns in the box: name, latitude, longitude, inhabitants.
pub fn towns(area: [f64; 4], n: usize) -> Vec<(&'static str, f64, f64, f64)> {
    let mut all: Vec<_> = GRID.values().flatten().filter(|p| inside(area, p.lat, p.lon)).map(|p| (p.name, p.lat, p.lon, p.people)).collect();
    all.sort_by(|a, b| b.3.total_cmp(&a.3).then(a.0.cmp(b.0)));
    all.truncate(n);
    all
}
