//! Coordinates → town name, offline. Data: GeoNames (CC BY 4.0).
use std::collections::HashMap;
use std::sync::LazyLock;

struct Place { name: &'static str, lat: f64, lon: f64, radius: f64 }

static GRID: LazyLock<HashMap<(i32, i32), Vec<Place>>> = LazyLock::new(|| {
    let mut grid: HashMap<_, Vec<Place>> = HashMap::new();
    for line in include_str!("../data/places.tsv").lines() {
        let mut f = line.split('\t');
        let (Some(name), Some(Ok(lat)), Some(Ok(lon)), Some(Ok(pop))) =
            (f.next(), f.next().map(str::parse::<f64>), f.next().map(str::parse::<f64>), f.next().map(str::parse::<f64>)) else { continue };
        // A big city reaches further from its centre than a village (Prague about 9 km).
        grid.entry((lat.floor() as i32, lon.floor() as i32)).or_default().push(Place { name, lat, lon, radius: pop.sqrt() * 0.008 });
    }
    grid
});

pub fn nearest(lat: f64, lon: f64) -> Option<&'static str> {
    if !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lon) || (lat.abs() < 0.01 && lon.abs() < 0.01) { return None }
    let (y, x) = (lat.floor() as i32, lon.floor() as i32);
    let mut best: Option<(f64, &str)> = None;
    for dy in -1..=1 {
        for dx in -1..=1 {
            for p in GRID.get(&(y + dy, x + dx)).into_iter().flatten() {
                let (a, b) = ((p.lat - lat) * 111.2, (p.lon - lon) * 111.2 * lat.to_radians().cos());
                let score = a.hypot(b) - p.radius;
                if score < 15.0 && best.is_none_or(|(s, _)| score < s) { best = Some((score, p.name)) }
            }
        }
    }
    best.map(|(_, n)| n)
}
