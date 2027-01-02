//! Where a point falls on the streets: the places of each street nearest to
//! it, on any edge a car may use, one way or the other.

use crate::fastmath_trig::{cos, haversine_m, to_radians};
use crate::street::flags::{ALLOWS_CAR, LINK};
use crate::street::link::{pair_bbox, Split};
use crate::street::StreetNetwork;

/// A metre of latitude, or of longitude at the equator, in 1e-7 degrees.
const UNITS_PER_M: f64 = 90.0;

/// A point as the distances to the streets are measured from it: on a plane
/// true to scale at its latitude.
#[derive(Debug, Clone, Copy)]
pub(super) struct Seen {
    /// Degrees.
    lat: f64,
    lon: f64,
    cos: f64,
}

/// A place on a street.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Place {
    /// The pair of edges.
    pub(super) pair: u32,
    /// Millimetres from the start of its forward edge.
    pub(super) along_mm: i32,
    /// The segment of its line and the place on it, 1e-7 degrees.
    seg: u32,
    fixed: (i32, i32),
    /// Metres from the point.
    pub(super) off_m: f64,
}

/// Whether a car may drive the directed edge, which is a street.
pub(super) fn open_to_cars(net: &StreetNetwork, e: usize) -> bool {
    net.edge_flags[e] & (ALLOWS_CAR | LINK) == ALLOWS_CAR && net.edge_speed_cms[e] > 0
}

impl Place {
    /// Millimetres from the start of directed edge `e` of the pair.
    pub(super) fn at_mm(&self, net: &StreetNetwork, e: u32) -> i32 {
        debug_assert_eq!(e / 2, self.pair);
        if e % 2 == 0 {
            self.along_mm
        } else {
            net.pair_length_mm[self.pair as usize] - self.along_mm
        }
    }

    /// `(lon, lat)`, degrees.
    pub(super) fn degrees(&self) -> [f64; 2] {
        [f64::from(self.fixed.1) / 1e7, f64::from(self.fixed.0) / 1e7]
    }

    /// The same place for another point.
    pub(super) fn seen_from(&self, (lat, lon): (f64, f64)) -> Place {
        let [here_lon, here_lat] = self.degrees();
        Place {
            off_m: haversine_m(lat, lon, here_lat, here_lon),
            ..*self
        }
    }

    /// The place as the end of a path.
    pub(super) fn split(&self, net: &StreetNetwork) -> Split {
        let k = self.pair as usize;
        Split {
            edge: 2 * self.pair,
            vertex0: net.pair_from[k],
            vertex1: net.pair_to[k],
            distance0_mm: self.along_mm,
            distance1_mm: net.pair_length_mm[k] - self.along_mm,
            distance_to_edge_mm: (self.off_m * 1000.0) as i32,
            seg: self.seg,
            fixed_lat: self.fixed.0,
            fixed_lon: self.fixed.1,
        }
    }
}

/// The place of a segment nearest to the point.
struct Near {
    square: f64,
    seg: usize,
    /// How far along the segment, 0 to 1.
    t: f64,
    /// Units along the line to it.
    along: f64,
}

impl Seen {
    pub(super) fn new((lat, lon): (f64, f64)) -> Seen {
        Seen {
            lat,
            lon,
            cos: cos(to_radians(lat)),
        }
    }

    /// Units east and north of the point.
    fn units_to(&self, (lat, lon): (i32, i32)) -> (f64, f64) {
        (
            (f64::from(lon) - self.lon * 1e7) * self.cos,
            f64::from(lat) - self.lat * 1e7,
        )
    }

    /// The nearest place of each segment of pair `k` between `from` and
    /// `to`, parts of its length from 0 to 1, and the units of its length.
    fn segments(&self, net: &StreetNetwork, k: usize, (from, to): (f64, f64)) -> (Vec<Near>, f64) {
        let points: Vec<(f64, f64)> = net.pair_points(k).map(|p| self.units_to(p)).collect();
        let length = |w: &[(f64, f64)]| {
            let (dx, dy) = (w[1].0 - w[0].0, w[1].1 - w[0].1);
            (dx * dx + dy * dy).sqrt()
        };
        let total: f64 = points.windows(2).map(length).sum();
        let (from, to) = (from * total, to * total);
        let mut before = 0.0;
        let mut out = Vec::with_capacity(points.len());
        for (seg, w) in points.windows(2).enumerate() {
            let len = length(w);
            let (start, end) = (before, before + len);
            before = end;
            if end < from || start > to {
                continue;
            }
            let ((x, y), (dx, dy)) = (w[0], (w[1].0 - w[0].0, w[1].1 - w[0].1));
            let t = if len > 0.0 {
                let t = -(x * dx + y * dy) / (len * len);
                let least = ((from - start) / len).clamp(0.0, 1.0);
                t.clamp(least, ((to - start) / len).clamp(least, 1.0))
            } else {
                0.0
            };
            let (px, py) = (x + t * dx, y + t * dy);
            out.push(Near {
                square: px * px + py * py,
                seg,
                t,
                along: start + t * len,
            });
        }
        (out, total)
    }

    fn place(&self, net: &StreetNetwork, k: usize, near: &Near, total: f64) -> Place {
        let mut ends = net.pair_points(k).skip(near.seg);
        let (a, b) = (ends.next().expect("a line"), ends.next().expect("a line"));
        // (the difference as a real number: that of two longitudes of a street
        // drawn across the 180th meridian does not fit an i32)
        let between =
            |a: i32, b: i32| (f64::from(a) + near.t * (f64::from(b) - f64::from(a))).round() as i32;
        let fixed = (between(a.0, b.0), between(a.1, b.1));
        let length = net.pair_length_mm[k];
        let part = if total > 0.0 { near.along / total } else { 0.0 };
        let mut place = Place {
            pair: k as u32,
            along_mm: ((part * f64::from(length)).round() as i32).clamp(0, length),
            seg: near.seg as u32,
            fixed,
            off_m: 0.0,
        };
        let [lon, lat] = place.degrees();
        place.off_m = haversine_m(self.lat, self.lon, lat, lon);
        place
    }

    /// The place of directed edge `e` nearest to the point, from `from_mm`
    /// to `to_mm` along it.
    pub(super) fn nearest_on(
        &self,
        net: &StreetNetwork,
        e: u32,
        from_mm: i32,
        to_mm: i32,
    ) -> Place {
        let k = e as usize / 2;
        let length = f64::from(net.pair_length_mm[k].max(1));
        let part = |mm: i32| (f64::from(mm) / length).clamp(0.0, 1.0);
        let range = if e % 2 == 0 {
            (part(from_mm), part(to_mm))
        } else {
            (1.0 - part(to_mm), 1.0 - part(from_mm))
        };
        let (near, total) = self.segments(net, k, range);
        let best = near
            .iter()
            .reduce(|a, b| if b.square < a.square { b } else { a })
            .expect("a line has a segment");
        self.place(net, k, best, total)
    }

    /// The places within `radius` metres of the point, nearest first, at
    /// most `most`. A street that comes by the point more than once, as a
    /// hairpin does, has a place each time, when they are at least `apart`
    /// metres from each other along it.
    pub(super) fn within(
        &self,
        net: &StreetNetwork,
        radius: f64,
        apart: f64,
        most: usize,
        scratch: &mut Vec<u32>,
    ) -> Vec<Place> {
        let units = radius * UNITS_PER_M;
        let (y, x) = (self.lat * 1e7, self.lon * 1e7);
        // a little wider: the index holds whole units
        let (dy, dx) = (units + 2.0, units / self.cos.max(1e-6) + 2.0);
        net.index.query(
            (y - dy) as i64,
            (x - dx) as i64,
            (y + dy) as i64,
            (x + dx) as i64,
            scratch,
        );
        scratch.sort_unstable();
        scratch.dedup();
        let mut out: Vec<Place> = Vec::new();
        for &k in scratch.iter() {
            let k = k as usize;
            let open = open_to_cars(net, 2 * k) || open_to_cars(net, 2 * k + 1);
            if !open || net.is_ferry(2 * k) {
                continue;
            }
            let (lat0, lon0, lat1, lon1) = pair_bbox(net, k);
            let beside = |x: f64, d: f64, from: i32, to: i32| {
                x + d < f64::from(from) || x - d > f64::from(to)
            };
            if beside(y, dy, lat0, lat1) || beside(x, dx, lon0, lon1) {
                continue;
            }
            let (near, total) = self.segments(net, k, (0.0, 1.0));
            let mut nearest: Vec<&Near> = (0..near.len())
                .filter(|&i| near[i].square <= units * units && is_nearest_around(&near, i))
                .map(|i| &near[i])
                .collect();
            nearest.sort_by(|a, b| a.square.total_cmp(&b.square));
            let mut kept: Vec<&Near> = Vec::new();
            for n in nearest {
                let far = |o: &&Near| (n.along - o.along).abs() >= apart * UNITS_PER_M;
                if kept.iter().all(far) {
                    kept.push(n);
                }
            }
            out.extend(kept.into_iter().map(|n| self.place(net, k, n, total)));
        }
        out.sort_by(|a, b| {
            let along = (a.pair, a.along_mm).cmp(&(b.pair, b.along_mm));
            a.off_m.total_cmp(&b.off_m).then(along)
        });
        out.truncate(most);
        out
    }
}

/// Whether the line goes away from the point both ways from the place of its
/// segment `i`.
fn is_nearest_around(near: &[Near], i: usize) -> bool {
    let before = near[i].t > 0.0 || i == 0 || near[i - 1].t >= 1.0;
    let after = near[i].t < 1.0 || i + 1 == near.len() || near[i + 1].t <= 0.0;
    before && after
}
