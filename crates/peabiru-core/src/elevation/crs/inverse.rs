//! From the systems of [`super::lookup`] to WGS 84 longitude and latitude,
//! for the lines of files ([`crate::read_traces`]). The elevation does not
//! use it.
//!
//! The steps are those of [`Crs::apply`] the other way round, from published
//! formulas: the Transverse Mercator by Snyder's inverse series (Map
//! Projections: A Working Manual, 1987, equations 8-12 and 8-17 to 8-25,
//! with 3-24 and 3-26 for the footpoint latitude), the American Polyconic by
//! his Newton-Raphson iteration (18-20 and 18-21, with the radius of
//! curvature of the meridian, 4-18), the pseudo-Mercator on the sphere (7-4
//! and 7-5), and the geocentric translation backwards (EPSG Guidance Note
//! 7-2, method 9603).
//!
//! The series are cut short and the height is not kept between the two
//! ellipsoids, so each step then looks at where [`Crs::apply`] puts its
//! result and moves it by what is missing: what comes out is the place that
//! [`Crs::apply`] takes to the coordinates given. The functions are
//! [`crate::fdlibm`]'s, so it is the same place on every machine.
//!
//! Against PROJ 9.8.1 with the same datum shifts, 20 thousand points per
//! system are within 4 mm up to 6 degrees from the central meridian, 2 cm up
//! to 9 and 8 cm up to 12, where the series of the projection itself ends
//! ([`REACH_TM`]). The shifts are those of the table of the elevation, but for
//! SAD69: the table has `-59, -11, -52`, which a raster is read with, and
//! lines are moved by `-67.35, 3.88, -38.22` ([`SAD69_OF_LINES`]), the
//! shift of EPSG:15485 that PROJ applies in Brazil, up to 17 m from the
//! other: a line drawn over a map elsewhere then falls on the same streets
//! here.

use super::{
    e2, from_geocentric, mlfn, polyconic, pseudo_mercator, to_degrees, to_geocentric,
    transverse_mercator, Crs, Datum, Ellipsoid, Projection, WGS84,
};
use crate::fdlibm;

/// SAD69 for the lines of files: the ellipsoid of the table and the
/// geocentric translation of EPSG:15485 (SAD69 to SIRGAS 2000 (1), by IBGE;
/// `TOWGS84[-67.35, 3.88, -38.22]`), from WGS 84 to SAD69 as the table
/// writes its own.
const SAD69_OF_LINES: [f64; 3] = [67.35, -3.88, 38.22];

/// Times a place is moved by what it misses. The formulas alone leave up to
/// 1.3e-7 degrees (14 mm) in the area of use of the systems, one round
/// 6e-12 and two the rounding.
const ROUNDS: usize = 2;
/// Metres, or degrees of a geographic system, that the result may miss.
const TOLERANCE_M: f64 = 1e-4;
const TOLERANCE_DEG: f64 = 1e-9;
/// Degrees from the central meridian: beyond them the coordinates are not
/// taken for places (a zone of the UTM has 3 on each side).
const REACH_TM: f64 = 12.0;
const REACH_POLYCONIC: f64 = 60.0;

/// An angle in degrees brought into [-180, 180].
fn roll(lon: f64) -> f64 {
    if lon.abs() <= 180.0 {
        lon
    } else {
        lon - 360.0 * (lon / 360.0 + 0.5).floor()
    }
}

/// Find what `forward` takes to `to`, with a `backward` that is nearly its
/// inverse.
fn refine(
    to: (f64, f64),
    forward: impl Fn(f64, f64) -> (f64, f64),
    backward: impl Fn(f64, f64) -> (f64, f64),
) -> (f64, f64) {
    let there = backward(to.0, to.1);
    let mut at = there;
    for _ in 0..ROUNDS {
        let (x, y) = forward(at.0, at.1);
        let back = backward(x, y);
        at.0 += roll(there.0 - back.0);
        at.1 += there.1 - back.1;
    }
    at
}

impl Crs {
    /// The WGS 84 longitude and latitude, in degrees, of a place in this
    /// system: easting and northing, or longitude and latitude. `None` when
    /// there is no such place, or it is too far from where the projection is
    /// used.
    pub(crate) fn invert(&self, x: f64, y: f64) -> Option<(f64, f64)> {
        let datum = match self.datum {
            Datum::Shift(e, _) if self.datum == super::SAD69 => Datum::Shift(e, SAD69_OF_LINES),
            datum => datum,
        };
        self.invert_by(datum, x, y)
    }

    /// [`Crs::invert`] with the datum given: with the system's own, what
    /// [`Crs::apply`] takes to `x` and `y`.
    fn invert_by(&self, datum: Datum, x: f64, y: f64) -> Option<(f64, f64)> {
        let e = self.datum.ellipsoid();
        let (lon, lat) = match self.projection {
            None => (x, y),
            Some(projection) => projection.invert(e, x, y)?,
        };
        // not so for a NaN either
        if !(lon.abs() <= 180.0 && lat.abs() <= 90.0) {
            return None;
        }
        let (e, shift) = match datum {
            Datum::Wgs84 => return Some((lon, lat)),
            Datum::Ellipsoid(e) => (e, [0.0; 3]),
            Datum::Shift(e, d) => (e, d),
        };
        let moved = |from: Ellipsoid, to: Ellipsoid, sign: f64, lon: f64, lat: f64| {
            let [x, y, z] = to_geocentric(from, lon, lat);
            let [dx, dy, dz] = shift.map(|d| sign * d);
            from_geocentric(to, [x + dx, y + dy, z + dz])
        };
        let forward = |lon, lat| moved(WGS84, e, 1.0, lon, lat);
        let (wlon, wlat) = refine((lon, lat), forward, |lon, lat| {
            moved(e, WGS84, -1.0, lon, lat)
        });
        let (flon, flat) = forward(wlon, wlat);
        let missed = roll(flon - lon).abs().max((flat - lat).abs());
        (missed <= TOLERANCE_DEG && wlat.abs() <= 90.0).then(|| (roll(wlon), wlat))
    }
}

impl Projection {
    /// Longitude and latitude in degrees on the ellipsoid `e`.
    fn invert(&self, e: Ellipsoid, x: f64, y: f64) -> Option<(f64, f64)> {
        let (cm, reach) = match *self {
            Projection::TransverseMercator { cm, .. } => (cm, REACH_TM),
            Projection::Polyconic { cm, .. } => (cm, REACH_POLYCONIC),
            Projection::PseudoMercator => (0.0, 180.0),
        };
        let forward = |lon, lat| match *self {
            Projection::TransverseMercator { cm, k0, fe, fn_ } => {
                transverse_mercator(e, cm, k0, fe, fn_, lon, lat)
            }
            Projection::Polyconic { cm, fe, fn_ } => polyconic(e, cm, fe, fn_, lon, lat),
            Projection::PseudoMercator => pseudo_mercator(e.a, lon, lat),
        };
        let backward = |x, y| match *self {
            Projection::TransverseMercator { cm, k0, fe, fn_ } => {
                let (lon, lat) = transverse_mercator_back(e, (x - fe) / k0, (y - fn_) / k0);
                (cm + lon, lat)
            }
            Projection::Polyconic { cm, fe, fn_ } => {
                let (lon, lat) = polyconic_back(e, x - fe, y - fn_);
                (cm + lon, lat)
            }
            Projection::PseudoMercator => pseudo_mercator_back(e.a, x, y),
        };
        let near = |(lon, lat): (f64, f64)| (lon - cm).abs() <= reach && lat.abs() <= 90.0;
        let (lon, lat) = match *self {
            // both ways are exact, and the two ends of the map, 180 degrees
            // away, come out an instant beyond them
            Projection::PseudoMercator => {
                let (lon, lat) = backward(x, y);
                let beyond = lon.abs() - 180.0;
                let at_end = beyond > 0.0 && beyond <= TOLERANCE_DEG;
                (if at_end { 180f64.copysign(lon) } else { lon }, lat)
            }
            _ if !near(backward(x, y)) => return None,
            _ => refine((x, y), forward, backward),
        };
        if !near((lon, lat)) {
            return None;
        }
        let (fx, fy) = forward(lon, lat);
        let missed = (fx - x).abs().max((fy - y).abs());
        (missed <= TOLERANCE_M).then(|| (roll(lon), lat))
    }
}

/// The inverse Transverse Mercator of coordinates without the false ones and
/// the scale factor: degrees from the central meridian, and latitude.
fn transverse_mercator_back(e: Ellipsoid, x: f64, y: f64) -> (f64, f64) {
    let es = e2(e);
    let root = (1.0 - es).sqrt();
    let e1 = (1.0 - root) / (1.0 + root);
    let mu = y / (e.a * (1.0 - es * (1.0 / 4.0 + es * (3.0 / 64.0 + es * (5.0 / 256.0)))));
    let s = |k: f64| fdlibm::sin(k * mu);
    let e12 = e1 * e1;
    let phi = mu
        + e1 * (3.0 / 2.0 - e12 * (27.0 / 32.0)) * s(2.0)
        + e12 * (21.0 / 16.0 - e12 * (55.0 / 32.0)) * s(4.0)
        + e12 * e1 * (151.0 / 96.0) * s(6.0)
        + e12 * e12 * (1097.0 / 512.0) * s(8.0);
    let (sin, cos) = (fdlibm::sin(phi), fdlibm::cos(phi));
    let tan = sin / cos;
    let ep2 = es / (1.0 - es);
    let c = ep2 * cos * cos;
    let t = tan * tan;
    let w = 1.0 - es * sin * sin;
    let n = e.a / w.sqrt();
    let r = e.a * (1.0 - es) / (w * w.sqrt());
    let d = x / n;
    let d2 = d * d;
    let lat = phi
        - (n * tan / r)
            * d2
            * (1.0 / 2.0
                - d2 * ((5.0 + 3.0 * t + 10.0 * c - 4.0 * c * c - 9.0 * ep2) / 24.0
                    - d2 * (61.0 + 90.0 * t + 298.0 * c + 45.0 * t * t
                        - 252.0 * ep2
                        - 3.0 * c * c)
                        / 720.0));
    let lon = d
        * (1.0
            - d2 * ((1.0 + 2.0 * t + c) / 6.0
                - d2 * (5.0 - 2.0 * c + 28.0 * t - 3.0 * c * c + 8.0 * ep2 + 24.0 * t * t)
                    / 120.0))
        / cos;
    (to_degrees(lon), to_degrees(lat))
}

/// The inverse American Polyconic of coordinates without the false ones, the
/// latitude of origin at the equator: degrees from the central meridian, and
/// latitude.
fn polyconic_back(e: Ellipsoid, x: f64, y: f64) -> (f64, f64) {
    let es = e2(e);
    let (x, a) = (x / e.a, y / e.a);
    if a.abs() <= 1e-10 {
        return (to_degrees(x), to_degrees(a));
    }
    let b = x * x + a * a;
    let mut phi = a;
    // `c` and the meridian distance of a latitude
    let of = |phi: f64| {
        let (sin, cos) = (fdlibm::sin(phi), fdlibm::cos(phi));
        let w = 1.0 - es * sin * sin;
        (w.sqrt() * sin / cos, mlfn(es, phi, sin, cos), w)
    };
    for _ in 0..20 {
        let (c, m, w) = of(phi);
        let slope = (1.0 - es) / (w * w.sqrt());
        let sin2 = fdlibm::sin(2.0 * phi);
        let mb = m * m + b;
        let by = (a * (c * m + 1.0) - m - 0.5 * mb * c)
            / (es * sin2 * (mb - 2.0 * a * m) / (4.0 * c) + (a - m) * (c * slope - 2.0 / sin2)
                - slope);
        phi -= by;
        if by.abs() <= 1e-15 {
            break;
        }
    }
    let (c, m, _) = of(phi);
    // the angle on the cone, whose sine and cosine 18-1 and 18-2 give
    let angle = fdlibm::atan2(x * c, 1.0 - (a - m) * c);
    (to_degrees(angle / fdlibm::sin(phi)), to_degrees(phi))
}

/// The inverse pseudo-Mercator, in degrees.
fn pseudo_mercator_back(a: f64, x: f64, y: f64) -> (f64, f64) {
    let half = fdlibm::atan(fdlibm::exp(y / a));
    let lat = 2.0 * half - std::f64::consts::FRAC_PI_2;
    (to_degrees(x / a), to_degrees(lat))
}

#[cfg(test)]
mod tests {
    use super::super::lookup;
    use super::*;
    use crate::street::link::tests::Rng;

    fn in_range(rng: &mut Rng, (low, high): (f64, f64)) -> f64 {
        low + (high - low) * (rng.next() >> 11) as f64 / (1u64 << 53) as f64
    }

    /// The worst error of a round trip, in degrees, of `n` places of a box
    /// of longitudes and latitudes.
    fn worst(code: u32, lon: (f64, f64), lat: (f64, f64), n: usize) -> f64 {
        let crs = lookup(code).unwrap();
        let mut rng = Rng(0x9e37_79b9_7f4a_7c15 ^ u64::from(code));
        let mut worst = 0.0f64;
        for _ in 0..n {
            let (lon, lat) = (roll(in_range(&mut rng, lon)), in_range(&mut rng, lat));
            let (x, y) = crs.apply(lon, lat);
            let Some((blon, blat)) = crs.invert_by(crs.datum, x, y) else {
                panic!("EPSG:{code}: {lon},{lat} -> {x},{y} is no place");
            };
            worst = worst.max(roll(blon - lon).abs()).max((blat - lat).abs());
        }
        worst
    }

    /// The codes of [`lookup`], all of them.
    fn codes() -> Vec<u32> {
        (1..=40_000).filter(|c| lookup(*c).is_some()).collect()
    }

    /// Where a system is used: longitudes and latitudes.
    fn area(code: u32) -> ((f64, f64), (f64, f64)) {
        let crs = lookup(code).unwrap();
        match crs.projection {
            None if code == 4326 => ((-180.0, 180.0), (-90.0, 90.0)),
            None => ((-122.2, -25.2), (-60.0, 33.0)),
            Some(Projection::PseudoMercator) => ((-180.0, 180.0), (-85.06, 85.06)),
            Some(Projection::Polyconic { .. }) => ((-74.1, -25.2), (-36.0, 7.1)),
            Some(Projection::TransverseMercator { cm, fn_, .. }) => {
                let far = if crs.datum == Datum::Wgs84 {
                    84.0
                } else {
                    34.0
                };
                let lat = if fn_ > 0.0 { (-far, 5.0) } else { (-5.0, far) };
                ((cm - 3.0, cm + 3.0), lat)
            }
        }
    }

    #[test]
    fn there_and_back() {
        let codes = codes();
        assert_eq!(codes.len(), 4 + 2 + 120 + 21 + 3 + 5 + 9 + 5);
        for code in codes {
            let (lon, lat) = area(code);
            let n = match lookup(code).unwrap().projection {
                Some(Projection::TransverseMercator { .. }) => 5_000,
                _ => 100_000,
            };
            let worst = worst(code, lon, lat, n);
            assert!(worst < 1e-9, "EPSG:{code}: {worst:e} degrees");
        }
    }

    /// Lines go on into the next zones.
    #[test]
    fn outside_of_the_zone() {
        for code in [31982, 32601, 32760, 29195, 22525] {
            let Some(Projection::TransverseMercator { cm, .. }) = lookup(code).unwrap().projection
            else {
                panic!()
            };
            for side in [-1.0, 1.0] {
                let edge = (cm + side * 2.999, cm + side * 9.0);
                let worst = worst(code, edge, (-60.0, 60.0), 50_000);
                assert!(worst < 1e-9, "EPSG:{code}: {worst:e} degrees");
            }
        }
    }

    #[test]
    fn places_that_are_easy_to_tell() {
        let near = |code: u32, (x, y): (f64, f64), lon: f64, lat: f64| {
            let (blon, blat) = lookup(code).unwrap().invert(x, y).unwrap();
            let missed = (blon - lon).abs().max((blat - lat).abs());
            assert!(missed < 1e-9, "EPSG:{code} {x},{y}: {blon},{blat}");
        };
        // the central meridian and the equator, on both sides of it
        near(31985, (500_000.0, 10_000_000.0), -33.0, 0.0);
        near(32725, (500_000.0, 10_000_000.0), -33.0, 0.0);
        near(32625, (500_000.0, 0.0), -33.0, 0.0);
        near(5880, (5_000_000.0, 10_000_000.0), -54.0, 0.0);
        near(3857, (0.0, 0.0), 0.0, 0.0);
        // the origin of the polyconic is a straight equator
        let degree = 6378137.0 * std::f64::consts::PI / 180.0;
        near(
            5880,
            (5_000_000.0 + 10.0 * degree, 10_000_000.0),
            -44.0,
            0.0,
        );
        near(3857, (-45.0 * degree, 0.0), -45.0, 0.0);
        // two places of Sao Paulo as PROJ 9.8.1 has them, in millimetres
        for (code, x, y, lon, lat) in [
            (
                31983,
                333_667.479_043,
                7_393_982.391_736,
                -46.62965,
                -23.55601,
            ),
            (
                31983,
                333_319.317_597,
                7_393_982.859_061,
                -46.63306,
                -23.55597,
            ),
        ] {
            let (blon, blat) = lookup(code).unwrap().invert(x, y).unwrap();
            assert!((blon - lon).abs().max((blat - lat).abs()) < 1e-7);
        }
        // south of the equator the northing is less than the false one, and
        // north of it more
        for (code, y, south) in [(31985, 9_000_000.0, true), (31985, 10_400_000.0, false)] {
            let (_, lat) = lookup(code).unwrap().invert(400_000.0, y).unwrap();
            assert_eq!(lat < 0.0, south);
        }
        // the zones by the antimeridian
        let (lon, _) = lookup(32760).unwrap().invert(900_000.0, 8e6).unwrap();
        assert!((-180.0..-179.0).contains(&lon), "{lon}");
        // WGS 84 is as it is
        let w = lookup(4326).unwrap();
        assert_eq!(w.invert(-51.25, -30.01), Some((-51.25, -30.01)));
    }

    /// SAD69 by the shift of EPSG:15485, as PROJ 9.8.1 has these places (its
    /// own choice for EPSG:4618 and EPSG:29193 in Brazil), and not by that of
    /// the table, which is some metres away.
    #[test]
    fn sad69_of_lines() {
        for (code, x, y, lon, lat) in [
            (
                4618,
                -34.9,
                -8.05,
                -34.900_320_712_056_58,
                -8.050_413_443_345_425,
            ),
            (
                4618,
                -46.63,
                -23.55,
                -46.630_453_415_381_01,
                -23.550_489_452_293_395,
            ),
            (
                29195,
                290_000.0,
                9_110_000.0,
                -34.905_833_718_868_28,
                -8.047_541_673_011_546,
            ),
            (
                29193,
                333_000.0,
                7_394_000.0,
                -46.636_632_179_931_425,
                -23.556_190_543_658_442,
            ),
        ] {
            let crs = lookup(code).unwrap();
            let (blon, blat) = crs.invert(x, y).unwrap();
            let missed = (blon - lon).abs().max((blat - lat).abs());
            assert!(missed < 1e-7, "EPSG:{code}: {blon},{blat}");
            let (tlon, tlat) = crs.invert_by(crs.datum, x, y).unwrap();
            let apart = (tlon - lon).abs().max((tlat - lat).abs());
            assert!(apart > 5e-5, "EPSG:{code}: the shift of the table");
        }
        // no other system is moved
        for code in [4674, 4225, 31983, 22523, 32723, 5880, 3857] {
            let crs = lookup(code).unwrap();
            let (x, y) = crs.apply(-46.63, -23.55);
            assert_eq!(crs.invert(x, y), crs.invert_by(crs.datum, x, y));
        }
    }

    /// The map of EPSG:3857 ends at 20037508.342789244 m, which the constants
    /// of the projection take to 180.00000000000003 degrees.
    #[test]
    fn the_two_ends_of_the_pseudo_mercator() {
        let crs = lookup(3857).unwrap();
        let end = 20_037_508.342_789_244;
        for (x, lon) in [
            (end, Some(180.0)),
            (end + 1e-7, Some(180.0)),
            (end + 1e-3, None),
            (20_037_508.35, None),
        ] {
            assert_eq!(crs.invert(x, 0.0).map(|p| p.0), lon, "{x}");
            assert_eq!(crs.invert(-x, 0.0).map(|p| p.0), lon.map(|l| -l), "-{x}");
        }
        let (lon, lat) = crs.invert(end, end).unwrap();
        assert!(
            lon == 180.0 && (lat - 85.051_128_779_806_59).abs() < 1e-9,
            "{lat}"
        );
    }

    #[test]
    fn what_is_no_place() {
        for code in [4326, 4674, 4618, 4225] {
            let crs = lookup(code).unwrap();
            for (x, y) in [(500_000.0, 7.4e6), (181.0, 0.0), (0.0, -90.5)] {
                assert_eq!(crs.invert(x, y), None, "EPSG:{code}");
            }
        }
        for code in codes() {
            let crs = lookup(code).unwrap();
            for (x, y) in [
                (f64::INFINITY, 0.0),
                (0.0, f64::NEG_INFINITY),
                (1e300, 1e300),
                (-1e300, 7.4e6),
            ] {
                assert_eq!(crs.invert(x, y), None, "EPSG:{code}: {x},{y}");
            }
            if code > 5000 && code != 5880 {
                assert_eq!(crs.invert(-3e8, 7.4e6), None, "EPSG:{code}");
            }
        }
        for code in [31985, 29195, 32725] {
            let crs = lookup(code).unwrap();
            // too far to the west, and past the pole
            assert_eq!(crs.invert(-4e6, 9e6), None);
            assert_eq!(crs.invert(500_000.0, -1e6), None);
        }
    }
}
