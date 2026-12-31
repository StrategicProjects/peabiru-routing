//! Which way along its street a car goes: the bearing of a street at the
//! place where a point meets it, and the direction that agrees with that of
//! the car ([`Bearing`]).

use super::flags::ALLOWS_CAR;
use super::geom::{azimuth, FIXED_FACTOR};
use super::link::Split;
use super::StreetNetwork;

/// The bearing a car that moves has where its trip starts, how far from it
/// that of the street may be, and how far from the car the point may be
/// ([`DrivingParams::bearings`](crate::DrivingParams::bearings),
/// [`SnapParams::bearing`](crate::SnapParams::bearing)): what the street and
/// the direction the car is on are told by
/// ([`snap_to_street`](crate::snap_to_street) has the rule).
///
/// It is compared with the bearing of the street at the place where the
/// point meets it: that of the piece of its line there, between two points
/// of the map, not that from one junction to the next. Where the place is
/// one of these points, at a bend, it is the bearing midway between those of
/// the two pieces. A street goes two ways, half a turn apart, and at most
/// one of them is within a tolerance of less than 90 degrees.
///
/// ```
/// let mut b = peabiru_core::Bearing::new(270.0); // to the west
/// assert_eq!((b.tolerance, b.accuracy), (90.0, 10.0));
/// b.tolerance = 45.0;
/// b.accuracy = 25.0; // a poor fix, in metres
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct Bearing {
    /// Degrees from north, clockwise: 0 to 360, both of which are north.
    pub degrees: f64,
    /// The largest difference that agrees, degrees either way, from 0 to
    /// 180 (default 90).
    pub tolerance: f64,
    /// Of the point, not of the bearing: how far it is from where the car
    /// is, metres: their standard deviation (default 10), as
    /// [`MatchParams::gps_accuracy`](crate::MatchParams::gps_accuracy). More
    /// than 0 and at most 1,000. It says how much farther than the nearest
    /// street one that agrees better with the bearing may be.
    pub accuracy: f64,
}

impl Bearing {
    /// A bearing with the default tolerance and accuracy.
    pub fn new(degrees: f64) -> Bearing {
        Bearing {
            degrees,
            tolerance: 90.0,
            accuracy: 10.0,
        }
    }

    /// Why the values are not those of a bearing.
    pub(crate) fn check(&self) -> Result<(), String> {
        let Bearing {
            degrees,
            tolerance,
            accuracy,
        } = *self;
        // a NaN is in no range
        if !(0.0..=360.0).contains(&degrees) {
            return Err(format!(
                "degrees must be from 0 to 360, clockwise from north, got {degrees}"
            ));
        }
        if !(0.0..=180.0).contains(&tolerance) {
            return Err(format!(
                "tolerance must be from 0 to 180 degrees, got {tolerance}"
            ));
        }
        if !(accuracy > 0.0 && accuracy <= 1000.0) {
            return Err(format!(
                "accuracy must be more than 0 and at most 1000 metres, got {accuracy}"
            ));
        }
        Ok(())
    }

    /// The degrees between this bearing and that of the street of a pair at
    /// a place of its line, in the direction of those open to cars that is
    /// nearest to it; `None` when that is more than the tolerance.
    pub(super) fn away_from_street(
        &self,
        net: &StreetNetwork,
        pair: usize,
        seg: usize,
        place: (i32, i32),
    ) -> Option<f64> {
        let forward = degrees_at(net, pair, seg, place);
        let sides = [(2 * pair, forward), (2 * pair + 1, forward + 180.0)];
        sides
            .into_iter()
            .filter(|s| open(net, s.0 as u32))
            .map(|s| self.away_from(s.1))
            .filter(|&away| away <= self.tolerance)
            .min_by(f64::total_cmp)
    }

    /// Degrees between this bearing and another, 0 to 180.
    fn away_from(&self, other: f64) -> f64 {
        let d = (self.degrees - other).rem_euclid(360.0);
        d.min(360.0 - d)
    }
}

/// The directed edge of the street of `split` that a car there starts
/// along: the one open to cars where only one is, whatever the bearing;
/// where both are, the only one that agrees with `bearing`, and `None`,
/// either, when there is no bearing, or neither or both agree.
pub(crate) fn heading(net: &StreetNetwork, split: &Split, bearing: Option<Bearing>) -> Option<u32> {
    let taken = Taken::at(net, split, bearing);
    (taken.agreed || !open(net, taken.edge ^ 1)).then_some(taken.edge)
}

/// Whether a car may go along a directed edge.
fn open(net: &StreetNetwork, e: u32) -> bool {
    net.edge_flags[e as usize] & ALLOWS_CAR != 0
}

/// The direction taken along the street a point meets.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Taken {
    pub(crate) edge: u32,
    /// The bearing of the street there, that way: degrees, 0 to 360 without
    /// the latter.
    pub(crate) degrees: f64,
    /// Whether a bearing was given and only this direction agrees with it.
    pub(crate) agreed: bool,
}

impl Taken {
    /// Of the directions a car may take, the one nearest to `bearing`; the
    /// one the street is drawn in between equals and without a bearing.
    pub(crate) fn at(net: &StreetNetwork, split: &Split, bearing: Option<Bearing>) -> Taken {
        let place = (split.fixed_lat, split.fixed_lon);
        let forward = degrees_at(net, split.edge as usize / 2, split.seg as usize, place);
        let backward = (forward + 180.0) % 360.0;
        let sides = [(split.edge, forward), (split.edge + 1, backward)];
        let away = |degrees: f64| bearing.map_or(0.0, |b| b.away_from(degrees));
        let agrees =
            |s: &(u32, f64)| open(net, s.0) && bearing.is_some_and(|b| away(s.1) <= b.tolerance);
        let [a, b] = sides;
        let second = open(net, b.0) && (!open(net, a.0) || away(b.1) < away(a.1));
        let (edge, degrees) = if second { b } else { a };
        Taken {
            edge,
            degrees,
            agreed: sides.iter().filter(|s| agrees(s)).count() == 1,
        }
    }
}

/// The bearing of the forward edge of pair `k` at a place of segment `seg`
/// of its line, degrees from north, 0 to 360 without the latter; 0 for a
/// street of no length.
fn degrees_at(net: &StreetNetwork, k: usize, seg: usize, place: (i32, i32)) -> f64 {
    let ends = || net.pair_points(k).skip(seg).take(2);
    // The points of the line before and after the place. On a point of the
    // line these are the first ones apart from it, whatever the segment.
    let (before, after) = if ends().any(|p| p == place) {
        (
            net.pair_points(k)
                .take(seg + 1)
                .filter(|&p| p != place)
                .last(),
            net.pair_points(k).skip(seg + 1).find(|&p| p != place),
        )
    } else {
        let mut ends = ends();
        return match (ends.next(), ends.next()) {
            (Some(a), Some(b)) => between(a, b),
            _ => 0.0,
        };
    };
    match (before, after) {
        (Some(a), Some(b)) => {
            let (into, out) = (between(a, place), between(place, b));
            let turn = (out - into + 180.0).rem_euclid(360.0) - 180.0;
            (into + turn / 2.0).rem_euclid(360.0) % 360.0
        }
        (Some(a), None) => between(a, place),
        (None, Some(b)) => between(place, b),
        (None, None) => 0.0,
    }
}

/// The bearing from one place to another, fixed-point `(lat, lon)`.
fn between(a: (i32, i32), b: (i32, i32)) -> f64 {
    let degrees = |p: (i32, i32)| (f64::from(p.1) / FIXED_FACTOR, f64::from(p.0) / FIXED_FACTOR);
    // a sum rounded up to 360 is 0
    azimuth(degrees(a), degrees(b))
        .to_degrees()
        .rem_euclid(360.0)
        % 360.0
}
