//! Geometry and number formatting of itineraries: edge lines as R5's
//! `Edge.getGeometry()` gives them, `Utils.getLinestringLength`, the
//! `TripLeg.getGeometry()` clean-up and the rounding of minutes.

use crate::street::link::Split;
use crate::street::StreetNetwork;
use std::cmp::Ordering;

/// A line as `(lon, lat)` degrees.
pub(crate) type Line = Vec<[f64; 2]>;

/// `Edge.getGeometry()` of directed edge `e`: the pair's points in floating
/// degrees (`fixed / 1e7`), reversed for a backward edge.
pub(crate) fn edge_line(net: &StreetNetwork, e: usize) -> Line {
    let mut pts: Line = net
        .pair_points(e / 2)
        .map(|(lat, lon)| [f64::from(lon) / 1e7, f64::from(lat) / 1e7])
        .collect();
    if e % 2 == 1 {
        pts.reverse();
    }
    pts
}

/// Whether place `d` of a street comes after place `o` of it
/// (`Greater`), as its line goes, or before it. Two places that no more than
/// the last digit of their coordinates tells apart, a centimetre, are the
/// same.
///
/// The metres of a split are not to be compared for this: they are
/// measured on the plane of its own point, and those of two points at
/// different latitudes may say the opposite of what the places do.
pub(crate) fn order_along(net: &StreetNetwork, o: &Split, d: &Split) -> Ordering {
    debug_assert_eq!(o.edge, d.edge);
    let apart = [
        i64::from(d.fixed_lat) - i64::from(o.fixed_lat),
        i64::from(d.fixed_lon) - i64::from(o.fixed_lon),
    ];
    if apart.iter().all(|x| x.abs() <= 1) {
        return Ordering::Equal;
    }
    d.seg.cmp(&o.seg).then_with(|| {
        let mut ends = net.pair_points(o.edge as usize / 2).skip(o.seg as usize);
        let (Some(a), Some(b)) = (ends.next(), ends.next()) else {
            return Ordering::Equal;
        };
        let along = [
            i64::from(b.0) - i64::from(a.0),
            i64::from(b.1) - i64::from(a.1),
        ];
        // by the coordinate that changes more: the rounding of the other may
        // go back
        let k = usize::from(along[1].abs() > along[0].abs());
        (along[k].signum() * apart[k]).cmp(&0)
    })
}

/// The line along one street segment from where the origin meets it (split
/// `o`) to where the destination does (split `d`, on the same pair of
/// edges): the two split points and the points of the segment's geometry
/// between them, in the order travelled.
pub(crate) fn split_to_split_line(net: &StreetNetwork, o: &Split, d: &Split) -> Line {
    debug_assert_eq!(o.edge, d.edge);
    let pt = |s: &Split| [f64::from(s.fixed_lon) / 1e7, f64::from(s.fixed_lat) / 1e7];
    let pts: Line = edge_line(net, o.edge as usize);
    let (a, b) = (o.seg as usize, d.seg as usize);
    let mut line: Line = Vec::with_capacity(b.abs_diff(a) + 2);
    line.push(pt(o));
    // segment `k` runs from point `k` to point `k + 1` of the forward edge
    if a < b {
        line.extend_from_slice(&pts[a + 1..=b]);
    } else if b < a {
        line.extend(pts[b + 1..=a].iter().rev());
    }
    line.push(pt(d));
    line
}

/// `Utils.getLinestringLength`: the haversine metres of every segment
/// (R5's `GeometryUtils.distance`), summed and rounded (`Math.round`); the
/// most an `i32` holds when it is more, as of the line of a feed that goes to
/// and fro over the Earth.
pub(crate) fn line_length_m(line: &[[f64; 2]]) -> i32 {
    i32::try_from(java_round(line_length_raw(line))).unwrap_or(i32::MAX)
}

/// [`line_length_m`] before rounding.
pub(crate) fn line_length_raw(line: &[[f64; 2]]) -> f64 {
    let mut acc = 0.0f64;
    for w in line.windows(2) {
        acc += crate::fastmath_trig::haversine_m(w[0][1], w[0][0], w[1][1], w[1][0]);
    }
    acc
}

/// The off-street stretch between a point `(lat, lon)` and where it meets
/// the street (its split), in haversine metres, as the last leg's line
/// measures it when it ends at the point.
pub(crate) fn off_street_m(split: &Split, point: (f64, f64)) -> f64 {
    crate::fastmath_trig::haversine_m(
        point.0,
        point.1,
        f64::from(split.fixed_lat) / 1e7,
        f64::from(split.fixed_lon) / 1e7,
    )
}

/// The seconds on foot of the off-street stretch of a split at `walk` m/s,
/// as the travel-time matrices and the start of a street search count
/// them: `distance_to_edge_mm / (int)(walk * 1000)`.
pub(crate) fn off_street_s(split: &Split, walk: f32) -> i32 {
    split.distance_to_edge_mm / ((walk * 1000.0f32) as i32)
}

/// `Math.round(double)` for the values met here (finite, not huge).
pub(crate) fn java_round(x: f64) -> i64 {
    (x + 0.5).floor() as i64
}

/// `Utils.roundTo1Place(seconds / 60.0)`: minutes to one decimal place.
pub(crate) fn minutes_1dp(seconds: i32) -> f64 {
    java_round(f64::from(seconds) / 60.0 * 10.0) as f64 / 10.0
}

/// `Utils.getTimeFromSeconds`: `HH:MM:SS`, hours past 24 as they come.
pub(crate) fn clock(seconds: i32) -> String {
    let s = seconds % 60;
    let m = (seconds / 60) % 60;
    let h = (seconds / 60) / 60;
    format!("{h:02}:{m:02}:{s:02}")
}

/// `TripLeg.getGeometry()`: consecutive repeated points dropped, unless
/// fewer than two would be left.
pub(crate) fn without_repeats(line: &[[f64; 2]]) -> Line {
    let mut out: Line = Vec::with_capacity(line.len());
    for &p in line {
        if out.last() != Some(&p) {
            out.push(p);
        }
    }
    if out.len() >= 2 && out.len() < line.len() {
        out
    } else {
        line.to_vec()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn minutes_round_like_java() {
        assert_eq!(minutes_1dp(0), 0.0);
        assert_eq!(minutes_1dp(3), 0.1); // 0.05 min -> 0.5 -> 1
        assert_eq!(minutes_1dp(1234), 20.6);
        assert_eq!(clock(14 * 3600 + 5 * 60 + 7), "14:05:07");
        assert_eq!(clock(25 * 3600), "25:00:00");
    }

    #[test]
    fn lengths_end_at_the_most_there_is_room_for() {
        let fro = |n: usize| -> Line { (0..n).map(|k| [90.0 * (k % 2) as f64, 0.0]).collect() };
        // a quarter of the Earth is 10,002 km
        assert_eq!(line_length_m(&fro(201)), 2_000_393_414);
        assert_eq!(line_length_m(&fro(221)), i32::MAX);
    }
}
