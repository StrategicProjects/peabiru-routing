//! Park-and-ride connectors (R5 `buildParkAndRideAreas` / `buildParkAndRideNodes`)
//! and the edge splits they make.
//!
//! The connectors themselves are dead ends for routing (two LINK edges in a
//! row are not allowed), but the splits change street edges: a split edge is
//! two edges with two rounded traversal times, and an area split also drops
//! the geometry. The connectors also enter the search queue, which matters
//! for R5's tie order. Splits here follow R5 literally, including two unit
//! slips in `Split.findOnEdge` that make area splits snap to an edge end.

use super::flags::*;
use super::geom::{first_last_angles, java_int, radians_to_brads, segment_fraction, FIXED_FACTOR};
use super::link::{find_split, Split};
use super::restrictions::Cuts;
use super::{Mode, StreetNetwork};
use crate::osm::budget::Budget;
use crate::osm::pbf::PbfError;
use std::collections::{HashMap, HashSet};

/// Splits closer than this to an edge end reuse the end vertex (R5 `SNAP_RADIUS_MM`).
pub const SNAP_RADIUS_MM: i32 = 5_000;
/// R5 stores `EdgeStore.DEFAULT_SPEED_KPH` (50) raw as the speed of new
/// edges, which reads back as 0.5 m/s.
const NEW_EDGE_SPEED_CMS: i16 = 50;

/// Whether a `park_ride` tag value marks a park-and-ride (anything but "no").
pub(crate) fn is_park_and_ride_value(v: &str) -> bool {
    !v.eq_ignore_ascii_case("no")
}

/// Recompute the bearings of pair `k` from its current geometry.
fn compute_angles(net: &mut StreetNetwork, k: usize) {
    let pts: Vec<(f64, f64)> = net
        .pair_points(k)
        .map(|(lat, lon)| (f64::from(lon) / FIXED_FACTOR, f64::from(lat) / FIXED_FACTOR))
        .collect();
    let (first, last) = first_last_angles(&pts);
    net.pair_in_brad[k] = radians_to_brads(first);
    net.pair_out_brad[k] = radians_to_brads(last);
}

/// Add a vertex at fixed-point coordinates.
pub(crate) fn add_vertex_fixed(net: &mut StreetNetwork, lat: i32, lon: i32) -> u32 {
    net.v_lat.push(lat);
    net.v_lon.push(lon);
    net.v_flags.push(0);
    (net.v_lat.len() - 1) as u32
}

/// Add an edge pair with straight geometry (R5 `addStreetPair`); flags and
/// speeds are zero / R5's raw default until set.
fn add_pair(net: &mut StreetNetwork, from: u32, to: u32, length_mm: i32, way: i64) -> usize {
    let k = net.pair_from.len();
    net.pair_from.push(from);
    net.pair_to.push(to);
    net.pair_length_mm.push(length_mm);
    net.pair_way.push(way);
    net.pair_class.push(4); // R5 addStreetPair: StreetClass.OTHER
    if let Some(names) = &mut net.names {
        names.push_unnamed();
    }
    if let Some(features) = &mut net.features {
        features.push_unmarked();
    }
    let at = net.geom.len() as u32;
    net.pair_geom.push([at, at]);
    net.pair_in_brad.push(0);
    net.pair_out_brad.push(0);
    net.edge_flags.extend([0, 0]);
    net.edge_speed_cms
        .extend([NEW_EDGE_SPEED_CMS, NEW_EDGE_SPEED_CMS]);
    compute_angles(net, k);
    k
}

/// Replace the intermediate geometry of pair `k`.
fn set_geometry(net: &mut StreetNetwork, k: usize, pts: &[(i32, i32)]) {
    let start = net.geom.len() as u32;
    net.geom.extend(pts.iter().map(|&(lat, lon)| [lat, lon]));
    let end = net.geom.len() as u32;
    net.pair_geom[k] = [start, end];
    compute_angles(net, k);
}

/// A 1 mm connector usable by every mode (R5 `allowAllModes` + LINK).
fn add_link(net: &mut StreetNetwork, from: u32, to: u32, next_generated_id: &mut i64) {
    let way = -*next_generated_id;
    *next_generated_id += 1;
    add_link_pair(net, from, to, 1, way);
}

/// A connector pair usable by every mode (R5 `allowAllModes` + LINK).
pub(crate) fn add_link_pair(net: &mut StreetNetwork, from: u32, to: u32, length_mm: i32, way: i64) {
    let k = add_pair(net, from, to, length_mm, way);
    let f = ALLOWS_PEDESTRIAN | ALLOWS_BIKE | ALLOWS_CAR | LINK;
    net.edge_flags[2 * k] = f;
    net.edge_flags[2 * k + 1] = f;
}

/// Second half of a split pair: copies flags and speeds of both directions,
/// and the class, the names and the features of the way.
fn add_second_half(
    net: &mut StreetNetwork,
    k: usize,
    new_vertex: u32,
    old_to: u32,
    length_mm: i32,
) -> usize {
    let way = net.pair_way[k];
    let n = add_pair(net, new_vertex, old_to, length_mm, way);
    net.edge_flags[2 * n] = net.edge_flags[2 * k];
    net.edge_flags[2 * n + 1] = net.edge_flags[2 * k + 1];
    net.edge_speed_cms[2 * n] = net.edge_speed_cms[2 * k];
    net.edge_speed_cms[2 * n + 1] = net.edge_speed_cms[2 * k + 1];
    net.pair_class[n] = net.pair_class[k];
    if let Some(names) = &mut net.names {
        names.copy(k, n);
    }
    if let Some(features) = &mut net.features {
        features.copy(k, n);
    }
    n
}

/// Put a new street pair in the edge index, once its geometry is final.
fn index_pair(net: &mut StreetNetwork, n: usize) {
    let bbox = super::link::pair_bbox(net, n);
    net.index.insert_extra(n as u32, bbox);
}

/// R5 `getOrCreateVertexNear`: link a point for `mode` and, unless the split
/// is within 5 m of an end, cut the edge there keeping its geometry. The cut
/// is noted in `cuts`, which the caller is to [`Cuts::mend`] the turn
/// restrictions with.
pub(crate) fn get_or_create_vertex_near(
    net: &mut StreetNetwork,
    cuts: &mut Cuts,
    lat: f64,
    lon: f64,
    mode: Mode,
) -> Option<u32> {
    let mut scratch = Vec::new();
    let s = find_split(net, lat, lon, mode, &mut scratch)?;
    let k = s.edge as usize / 2;
    if s.distance0_mm < SNAP_RADIUS_MM || s.distance1_mm < SNAP_RADIUS_MM {
        return Some(if s.distance0_mm < s.distance1_mm {
            net.pair_from[k]
        } else {
            net.pair_to[k]
        });
    }
    let v = add_vertex_fixed(net, s.fixed_lat, s.fixed_lon);
    let old_to = net.pair_to[k];
    let inner = net.pair_points(k).skip(1);
    let [a, b] = net.pair_geom[k];
    let mid: Vec<(i32, i32)> = inner.take((b - a) as usize).collect();
    let seg = s.seg as usize;
    let (pre, post) = if mid.is_empty() {
        (Vec::new(), Vec::new())
    } else {
        (
            mid[..seg.min(mid.len())].to_vec(),
            mid[seg.min(mid.len())..].to_vec(),
        )
    };
    net.pair_length_mm[k] = s.distance0_mm;
    net.pair_to[k] = v;
    set_geometry(net, k, &pre);
    let n = add_second_half(net, k, v, old_to, s.distance1_mm);
    set_geometry(net, n, &post);
    index_pair(net, n);
    cuts.cut(k, n);
    Some(v)
}

/// R5 `Split.findOnEdge`, slips included: the "best" segment is the
/// shortest one (it compares segment lengths, not distances to the point),
/// and its distance along the edge is never kept. `best.setFrom(curr)`
/// copies the edge, segment, fraction and point but not `distance0_mm`, so
/// the best split always has `distance0_mm = 0` (the default) and
/// `distance1_mm` = the edge's length: [`split_edge`] then never cuts the
/// edge but returns its from vertex (its to vertex for an edge of length
/// 0). A park-and-ride area is thus linked to the from vertex of each pair
/// its outline crosses.
fn find_on_edge(net: &StreetNetwork, lat: f64, lon: f64, k: usize) -> Split {
    let fixed_lat = java_int(lat * FIXED_FACTOR);
    let fixed_lon = java_int(lon * FIXED_FACTOR);
    let cos_lat = lat.to_radians().cos();
    let pts: Vec<(i32, i32)> = net.pair_points(k).collect();
    let mut best = (i64::MAX, 0usize, 0i32, 0i32); // (d2, seg, lat, lon)
    for (seg, w) in pts.windows(2).enumerate() {
        let ((lat0, lon0), (lat1, lon1)) = (w[0], w[1]);
        let frac = segment_fraction(lon0, lat0, lon1, lat1, fixed_lon, fixed_lat, cos_lat);
        let p_lon = java_int(f64::from(lon0) + frac * f64::from(lon1 - lon0));
        let p_lat = java_int(f64::from(lat0) + frac * f64::from(lat1 - lat0));
        let dx = f64::from(lon1.wrapping_sub(lon0)) * cos_lat;
        let dy = f64::from(lat1.wrapping_sub(lat0));
        let d2 = (dx * dx + dy * dy) as i64;
        if d2 < best.0 {
            best = (d2, seg, p_lat, p_lon);
        }
    }
    // `best.distance0_mm` keeps its default 0, which is never above the
    // length, so `distance1_mm` is the whole length
    let len = net.pair_length_mm[k];
    Split {
        edge: (2 * k) as u32,
        vertex0: net.pair_from[k],
        vertex1: net.pair_to[k],
        distance0_mm: 0,
        distance1_mm: len,
        distance_to_edge_mm: 0,
        seg: best.1 as u32,
        fixed_lat: best.2,
        fixed_lon: best.3,
    }
}

/// R5 `splitEdge`: like [`get_or_create_vertex_near`] but both halves lose
/// their geometry.
fn split_edge(net: &mut StreetNetwork, cuts: &mut Cuts, s: &Split) -> u32 {
    let k = s.edge as usize / 2;
    if s.distance0_mm < SNAP_RADIUS_MM || s.distance1_mm < SNAP_RADIUS_MM {
        return if s.distance0_mm < s.distance1_mm {
            net.pair_from[k]
        } else {
            net.pair_to[k]
        };
    }
    let v = add_vertex_fixed(net, s.fixed_lat, s.fixed_lon);
    let old_to = net.pair_to[k];
    net.pair_length_mm[k] = s.distance0_mm;
    net.pair_to[k] = v;
    set_geometry(net, k, &[]);
    let n = add_second_half(net, k, v, old_to, s.distance1_mm);
    index_pair(net, n);
    cuts.cut(k, n);
    v
}

/// One component of a line-line intersection.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Component {
    Point(f64, f64),
    Line,
}

type Point = (f64, f64);

/// A segment of an outline and its box, `[min_x, max_x, min_y, max_y]`.
type Side = ([f64; 4], Point, Point);

fn side(w: &[Point]) -> Side {
    let (p, q) = (w[0], w[1]);
    let of = [p.0.min(q.0), p.0.max(q.0), p.1.min(q.1), p.1.max(q.1)];
    (of, p, q)
}

/// Two numbers that tell a point from every other.
fn key(p: Point) -> [u64; 2] {
    // (0 and -0 are one)
    [p.0 + 0.0, p.1 + 0.0].map(f64::to_bits)
}

/// The outline of a park-and-ride, for streets to be crossed with.
struct Outline {
    /// Its segments, each once, from west to east.
    sides: Vec<Side>,
    /// Those from a place to the same one, as of nodes one on the other.
    dots: Vec<Side>,
}

/// Whether the segment is one point. Such a one meets those on whose line it
/// is where their boxes need not ([`segment_intersection`]).
fn is_dot(side: &Side) -> bool {
    side.1 == side.2
}

impl Outline {
    fn of(points: &[Point]) -> Self {
        let mut seen = HashSet::new();
        let sides = points.windows(2).map(side);
        let sides = sides.filter(|s| seen.insert([key(s.1), key(s.2)]));
        let (dots, mut sides): (Vec<Side>, Vec<Side>) = sides.partition(is_dot);
        sides.sort_by(|a, b| a.0[0].total_cmp(&b.0[0]));
        Outline { sides, dots }
    }

    /// Intersection of a polyline with the outline (points as `(x, y)`), as
    /// JTS 1.13 `LineString.intersection` lists it: isolated points sorted by
    /// x then y, then one line per collinear overlap. What is compared is
    /// spent of `work`.
    fn intersection(&self, line: &[Point], work: &Budget) -> Result<Vec<Component>, PbfError> {
        let mut points: Vec<Point> = Vec::new();
        let mut overlaps: Vec<Side> = Vec::new();
        for one in line.windows(2).map(side) {
            let (of, p, q) = one;
            let dot = is_dot(&one);
            let n = match dot {
                true => self.sides.len(),
                false => self.sides.partition_point(|s| s.0[0] <= of[1]),
            };
            work.spend(n + self.dots.len())?;
            let apart = |by: &[f64; 4]| !dot && (by[1] < of[0] || by[3] < of[2] || by[2] > of[3]);
            let near = self.sides[..n].iter().filter(|s| !apart(&s.0));
            for &(_, a, b) in near.chain(&self.dots) {
                match segment_intersection(p, q, a, b) {
                    SegX::None => continue,
                    SegX::Point(p) => points.push(p),
                    SegX::Overlap(p, q) => overlaps.push(side(&[p, q])),
                }
                work.spend(FOUND)?;
            }
        }
        // (there and back again, a street has the same ones many times)
        let mut seen = HashSet::new();
        overlaps.retain(|o| seen.insert([key(o.1), key(o.2)]));
        overlaps.sort_by(|a, b| a.0[0].total_cmp(&b.0[0]));
        points.sort_by(|p, q| p.0.total_cmp(&q.0).then(p.1.total_cmp(&q.1)));
        points.dedup();
        let mut out = Vec::new();
        for p in points {
            let n = overlaps.partition_point(|o| o.0[0] <= p.0);
            work.spend(n)?;
            if !overlaps[..n].iter().any(|o| on_segment(p, o.1, o.2)) {
                out.push(Component::Point(p.0, p.1));
            }
        }
        out.extend(std::iter::repeat(Component::Line).take(runs(&overlaps)));
        Ok(out)
    }
}

/// How many lines the overlaps make, those with an end in common being of
/// the same one: contiguous overlaps merge into one line in JTS.
fn runs(overlaps: &[Side]) -> usize {
    let mut of_end: HashMap<[u64; 2], usize> = HashMap::new();
    // the line of each overlap, or another that is the same line
    let mut line: Vec<usize> = (0..overlaps.len()).collect();
    fn first(line: &mut [usize], mut i: usize) -> usize {
        while line[i] != i {
            line[i] = line[line[i]];
            i = line[i];
        }
        i
    }
    for (i, &(_, p, q)) in overlaps.iter().enumerate() {
        for end in [p, q] {
            let other = *of_end.entry(key(end)).or_insert(i);
            let (a, b) = (first(&mut line, i), first(&mut line, other));
            line[a] = b;
        }
    }
    (0..line.len()).filter(|&i| line[i] == i).count()
}

enum SegX {
    None,
    Point((f64, f64)),
    Overlap((f64, f64), (f64, f64)),
}

fn cross(o: (f64, f64), a: (f64, f64), b: (f64, f64)) -> f64 {
    (a.0 - o.0) * (b.1 - o.1) - (a.1 - o.1) * (b.0 - o.0)
}

fn on_segment(p: (f64, f64), a: (f64, f64), b: (f64, f64)) -> bool {
    cross(a, b, p) == 0.0
        && p.0 >= a.0.min(b.0)
        && p.0 <= a.0.max(b.0)
        && p.1 >= a.1.min(b.1)
        && p.1 <= a.1.max(b.1)
}

fn segment_intersection(p1: (f64, f64), p2: (f64, f64), q1: (f64, f64), q2: (f64, f64)) -> SegX {
    let d1 = cross(q1, q2, p1);
    let d2 = cross(q1, q2, p2);
    let d3 = cross(p1, p2, q1);
    let d4 = cross(p1, p2, q2);
    if d1 == 0.0 && d2 == 0.0 {
        // collinear: overlap of the projections
        let along = |p: (f64, f64)| {
            if (p2.0 - p1.0).abs() >= (p2.1 - p1.1).abs() {
                p.0
            } else {
                p.1
            }
        };
        let mut ends = [
            (along(p1), p1),
            (along(p2), p2),
            (along(q1), q1),
            (along(q2), q2),
        ];
        let (pa, pb) = (along(p1).min(along(p2)), along(p1).max(along(p2)));
        let (qa, qb) = (along(q1).min(along(q2)), along(q1).max(along(q2)));
        let lo = pa.max(qa);
        let hi = pb.min(qb);
        if lo > hi {
            return SegX::None;
        }
        ends.sort_by(|a, b| a.0.total_cmp(&b.0));
        let at = |t: f64| ends.iter().find(|e| e.0 == t).map(|e| e.1).unwrap();
        return if lo == hi {
            SegX::Point(at(lo))
        } else {
            SegX::Overlap(at(lo), at(hi))
        };
    }
    let straddles = |a: f64, b: f64| (a > 0.0 && b < 0.0) || (a < 0.0 && b > 0.0);
    if straddles(d1, d2) && straddles(d3, d4) {
        let t = d1 / (d1 - d2);
        return SegX::Point((p1.0 + t * (p2.0 - p1.0), p1.1 + t * (p2.1 - p1.1)));
    }
    for (p, a, b) in [(p1, q1, q2), (p2, q1, q2), (q1, p1, p2), (q2, p1, p2)] {
        if on_segment(p, a, b) {
            return SegX::Point(p);
        }
    }
    SegX::None
}

/// Centroid of a polyline as JTS computes it: segment midpoints weighted by
/// length, or the first point when the line has no length.
fn line_centroid(pts: &[(f64, f64)]) -> (f64, f64) {
    let (mut sx, mut sy, mut total) = (0.0, 0.0, 0.0);
    for w in pts.windows(2) {
        let len = ((w[1].0 - w[0].0).powi(2) + (w[1].1 - w[0].1).powi(2)).sqrt();
        total += len;
        sx += len * (w[0].0 + w[1].0) / 2.0;
        sy += len * (w[0].1 + w[1].1) / 2.0;
    }
    if total > 0.0 {
        (sx / total, sy / total)
    } else {
        pts[0]
    }
}

/// The bound on what is compared to link the park-and-rides to the streets,
/// for any file and for each of them, in pairs of segments, mostly; and what a
/// connector and an intersection count for, which are kept. In Helsinki, Chile
/// and Brazil a park-and-ride takes 2,000 to 8,300.
const WORK: (u64, u64) = (1 << 28, 1 << 16);
const CONNECTOR: usize = 256;
const FOUND: usize = 64;
/// The bound on the points of the streets that the park-and-ride nodes cut,
/// which the parts have again, and on their cells in the index of the
/// streets. In the same places a node takes 4 to 10.
const ROOM: (u64, u64) = (1 << 22, 1 << 10);

/// Add park-and-ride connectors. `areas` are the node coordinates of each
/// park-and-ride way as `(lat, lon)` R5 fixed-point, in way id order;
/// `nodes` are park-and-ride nodes as `(lat, lon)` degrees, in node id order.
/// Returns the streets it cuts, for the turn restrictions; an error when they
/// are so large, or so many on one street, that it would take time or memory
/// with no proportion to them.
pub(crate) fn apply_park_and_ride(
    net: &mut StreetNetwork,
    areas: &[Vec<(i32, i32)>],
    nodes: &[(f64, f64)],
) -> Result<Cuts, PbfError> {
    let mut cuts = Cuts::default();
    let work = Budget::new(
        WORK.0 + WORK.1 * (areas.len() + nodes.len()) as u64,
        "its park-and-rides cross too many streets in too many places",
    );
    let room = Budget::new(
        ROOM.0 + ROOM.1 * nodes.len() as u64,
        "its park-and-rides cut very long streets too many times",
    );
    let mut next_id = 1i64;
    let mut scratch = Vec::new();
    for area in areas {
        if area.is_empty() {
            continue;
        }
        let coords: Vec<(f64, f64)> = area
            .iter()
            .map(|&(lat, lon)| (f64::from(lon) / FIXED_FACTOR, f64::from(lat) / FIXED_FACTOR))
            .collect();
        let (cx, cy) = line_centroid(&coords);
        let center = add_vertex_fixed(
            net,
            java_int(cy * FIXED_FACTOR),
            java_int(cx * FIXED_FACTOR),
        );
        net.v_flags[center as usize] |= super::vertex_flags::PARK_AND_RIDE;
        let fixed = |d: f64| i64::from(java_int(d * FIXED_FACTOR));
        let min_x = coords.iter().map(|c| c.0).fold(f64::INFINITY, f64::min);
        let max_x = coords.iter().map(|c| c.0).fold(f64::NEG_INFINITY, f64::max);
        let min_y = coords.iter().map(|c| c.1).fold(f64::INFINITY, f64::min);
        let max_y = coords.iter().map(|c| c.1).fold(f64::NEG_INFINITY, f64::max);
        net.index.query(
            fixed(min_y),
            fixed(min_x),
            fixed(max_y),
            fixed(max_x),
            &mut scratch,
        );
        scratch.sort_unstable();
        scratch.dedup();
        // (the rows of the index, and what was found in them)
        let rows = (max_y - min_y) * FIXED_FACTOR / 50_000.0;
        work.spend(rows as usize + scratch.len())?;
        let outline = Outline::of(&coords);
        let candidates = scratch.clone();
        for k in candidates {
            let k = k as usize;
            let f = net.edge_flags[2 * k];
            if f & LINKABLE == 0 || f & LINK != 0 {
                continue;
            }
            let edge: Vec<(f64, f64)> = net
                .pair_points(k)
                .map(|(lat, lon)| (f64::from(lon) / FIXED_FACTOR, f64::from(lat) / FIXED_FACTOR))
                .collect();
            for c in outline.intersection(&edge, &work)? {
                work.spend(CONNECTOR + edge.len())?;
                let targets: Vec<(f64, f64)> = match c {
                    Component::Point(x, y) => vec![(x, y)],
                    // R5 uses the park-and-ride way's own ends here
                    Component::Line => vec![coords[0], coords[coords.len() - 1]],
                };
                for (x, y) in targets {
                    let s = find_on_edge(net, y, x, k);
                    let target = split_edge(net, &mut cuts, &s);
                    add_link(net, center, target, &mut next_id);
                }
            }
        }
    }
    for &(lat, lon) in nodes {
        let center = add_vertex_fixed(
            net,
            java_int(lat * FIXED_FACTOR),
            java_int(lon * FIXED_FACTOR),
        );
        net.v_flags[center as usize] |= super::vertex_flags::PARK_AND_RIDE;
        let mut vertex = |net: &mut StreetNetwork, mode: Mode| {
            // what the street takes that is cut: its points again, and its
            // cells in the index
            let split = find_split(net, lat, lon, mode, &mut scratch);
            work.spend(scratch.len() + CONNECTOR)?;
            if let Some(split) = split {
                let k = split.edge as usize / 2;
                let [a, b] = net.pair_geom[k];
                let (lat0, lon0, lat1, lon1) = super::link::pair_bbox(net, k);
                let along = |a: i32, b: i32| ((i64::from(b) - i64::from(a)) / 50_000 + 1) as usize;
                room.spend((b - a) as usize + along(lat0, lat1) * along(lon0, lon1))?;
            }
            Ok::<_, PbfError>(get_or_create_vertex_near(net, &mut cuts, lat, lon, mode))
        };
        let Some(walking) = vertex(net, Mode::Walk)? else {
            continue;
        };
        add_link(net, center, walking, &mut next_id);
        let Some(driving) = vertex(net, Mode::Car)? else {
            continue; // R5 links the car side only if one is found
        };
        if driving == walking {
            continue;
        }
        add_link(net, center, driving, &mut next_id);
    }
    Ok(cuts)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The same by its definition: every pair of segments, every overlap for
    /// each point and for each other overlap.
    fn by_definition(a: &[Point], b: &[Point]) -> Vec<Component> {
        let (mut points, mut overlaps) = (Vec::new(), Vec::new());
        for sa in a.windows(2) {
            for sb in b.windows(2) {
                match segment_intersection(sa[0], sa[1], sb[0], sb[1]) {
                    SegX::None => {}
                    SegX::Point(p) => points.push(p),
                    SegX::Overlap(p, q) => overlaps.push((p, q)),
                }
            }
        }
        points.retain(|&p| !overlaps.iter().any(|&(u, v)| on_segment(p, u, v)));
        points.sort_by(|p: &Point, q| p.0.total_cmp(&q.0).then(p.1.total_cmp(&q.1)));
        points.dedup();
        let touches = |a: &(Point, Point), b: &(Point, Point)| {
            a.0 == b.0 || a.0 == b.1 || a.1 == b.0 || a.1 == b.1
        };
        let mut out: Vec<Component> = points.iter().map(|p| Component::Point(p.0, p.1)).collect();
        while let Some(one) = overlaps.pop() {
            let mut line = vec![one];
            while let Some(of_it) = line.pop() {
                let (more, rest) = overlaps.iter().partition(|o| touches(&of_it, o));
                line.extend::<Vec<_>>(more);
                overlaps = rest;
            }
            out.push(Component::Line);
        }
        out
    }

    fn line_intersection(a: &[Point], b: &[Point]) -> Vec<Component> {
        let found = Outline::of(b).intersection(a, &Budget::new(1 << 20, ""));
        let found = found.unwrap();
        assert_eq!(found, by_definition(a, b), "{a:?} {b:?}");
        found
    }

    /// Lines over few points and over more, on a lattice of 1e-7 degrees far
    /// from 0, so that they cross, touch, run along each other and go back
    /// over themselves.
    #[test]
    fn lines_meet_by_the_definition() {
        let mut rng = crate::street::link::tests::Rng(11);
        let (mut points, mut lines) = (0, 0);
        for round in 0..3_000u64 {
            let side = [2, 3, 5, 40][round as usize % 4];
            let step = [1.0, 1_000.0, 50_000.0][round as usize % 3];
            let mut line = |most: u64| -> Vec<Point> {
                let n = 2 + rng.next() % most;
                let mut at = |from: f64| (from + step * (rng.next() % side) as f64) / 1e7;
                (0..n)
                    .map(|_| (at(-466_000_000.0), at(-235_000_000.0)))
                    .collect()
            };
            let (a, b) = (line(12), line(20));
            for c in line_intersection(&a, &b) {
                match c {
                    Component::Point(..) => points += 1,
                    Component::Line => lines += 1,
                }
            }
        }
        assert!(points > 5_000 && lines > 1_000, "{points} {lines}");
    }

    #[test]
    fn crossing_lines_meet_in_one_point() {
        let a = [(0.0, 0.0), (2.0, 2.0)];
        let b = [(0.0, 2.0), (2.0, 0.0)];
        assert_eq!(line_intersection(&a, &b), vec![Component::Point(1.0, 1.0)]);
    }

    #[test]
    fn touching_and_overlapping_lines() {
        // b touches a at a vertex
        let a = [(0.0, 0.0), (1.0, 0.0), (2.0, 0.0)];
        let b = [(1.0, 0.0), (1.0, 1.0)];
        assert_eq!(line_intersection(&a, &b), vec![Component::Point(1.0, 0.0)]);
        // collinear overlap over two segments is one line
        let c = [(0.5, 0.0), (1.5, 0.0)];
        assert_eq!(line_intersection(&a, &c), vec![Component::Line]);
        // disjoint
        let d = [(0.0, 1.0), (2.0, 1.0)];
        assert!(line_intersection(&a, &d).is_empty());
    }

    #[test]
    fn centroid_weights_segments_by_length() {
        let c = line_centroid(&[(0.0, 0.0), (2.0, 0.0), (2.0, 1.0)]);
        // segments of length 2 (midpoint (1,0)) and 1 (midpoint (2,0.5))
        assert!((c.0 - 4.0 / 3.0).abs() < 1e-12 && (c.1 - 0.5 / 3.0).abs() < 1e-12);
    }
}

#[cfg(test)]
mod network_tests {
    use super::{find_on_edge, split_edge, Cuts, FIXED_FACTOR};
    use crate::osm::pbf::{Extract, Tags, Way};
    use crate::street::build::network_from_extract;
    use crate::street::flags::LINK;
    use crate::street::router::{street_seconds, Mode};

    /// A 7 x 7 grid of residential streets 1e-3 degrees apart, optionally
    /// with a park-and-ride node beside the middle of the bottom-left street.
    fn grid(park_ride: bool) -> Extract {
        let n = 7;
        let id = |r: usize, c: usize| (1 + r * n + c) as i64;
        let tags = || Tags(vec![("highway".into(), "residential".into())]);
        let mut ways = Vec::new();
        for r in 0..n {
            ways.push(Way {
                id: 1000 + r as i64,
                tags: tags(),
                nodes: (0..n).map(|c| id(r, c)).collect(),
            });
        }
        for c in 0..n {
            ways.push(Way {
                id: 2000 + c as i64,
                tags: tags(),
                nodes: (0..n).map(|r| id(r, c)).collect(),
            });
        }
        let node_ids: Vec<i64> = (0..n * n).map(|i| 1 + i as i64).collect();
        let pois = if park_ride {
            // 20 m north of the street between (1,1) and (1,2): lat 1e-3, lon 1.5e-3
            vec![(9_999, 10_000 + 180, 15_000)]
        } else {
            Vec::new()
        };
        Extract {
            ref_counts: vec![2; node_ids.len()],
            lat: node_ids
                .iter()
                .map(|&i| (((i - 1) as usize / n) * 10_000) as i32)
                .collect(),
            lon: node_ids
                .iter()
                .map(|&i| (((i - 1) as usize % n) * 10_000) as i32)
                .collect(),
            node_ids,
            ways,
            pois,
            ..Extract::default()
        }
    }

    #[test]
    fn park_and_ride_node_splits_the_nearest_street_and_links_to_it() {
        let plain = network_from_extract(grid(false));
        let net = network_from_extract(grid(true));
        // one split (a new pair) and one connector pair; walk and car link
        // to the same new vertex, so there is no second connector
        assert_eq!(net.pair_from.len(), plain.pair_from.len() + 2);
        assert_eq!(net.n_vertices(), plain.n_vertices() + 2);
        let links = (0..net.n_edges())
            .filter(|&e| net.edge_flags[e] & LINK != 0)
            .count();
        assert_eq!(links, 2);
        // the split pair keeps its length in total
        let total = |n: &crate::street::StreetNetwork| {
            n.pair_length_mm.iter().map(|&l| i64::from(l)).sum::<i64>()
        };
        assert!((total(&net) - 1 - total(&plain)).abs() <= 1);
        // the connector is a dead end: a car trip past it is unchanged or
        // differs only by the extra rounding of the split street
        let from = (1e-3 + 2e-5, 0.3e-3);
        let to = (1e-3 + 2e-5, 5.7e-3);
        let a = street_seconds(&plain, from, to, Mode::Car).unwrap();
        let b = street_seconds(&net, from, to, Mode::Car).unwrap();
        assert!((0..=1).contains(&(b - a)), "{a} vs {b}");
    }

    /// R5's `findOnEdge` never keeps the distance along the edge
    /// (`Split.setFrom` does not copy `distance0_mm`), so a park-and-ride
    /// area that crosses a street links to the street's from vertex,
    /// wherever it crosses, and no street is cut. A regression test: the
    /// distance was computed before, which linked to the to vertex
    /// instead and, on Porto Alegre with its stops linked, changed car
    /// times through R5's queue order.
    #[test]
    fn park_and_ride_areas_link_to_the_from_vertex() {
        let mut net = network_from_extract(grid(false));
        let (pairs, vertices) = (net.pair_from.len(), net.n_vertices());
        for k in [0usize, 3, pairs / 2, pairs - 1] {
            let (a, b) = (net.pair_from[k] as usize, net.pair_to[k] as usize);
            for f in [0.1, 0.5, 0.97] {
                let lat = (f64::from(net.v_lat[a]) * (1.0 - f) + f64::from(net.v_lat[b]) * f)
                    / FIXED_FACTOR;
                let lon = (f64::from(net.v_lon[a]) * (1.0 - f) + f64::from(net.v_lon[b]) * f)
                    / FIXED_FACTOR;
                let s = find_on_edge(&net, lat, lon, k);
                assert_eq!((s.distance0_mm, s.distance1_mm), (0, net.pair_length_mm[k]));
                assert_eq!(split_edge(&mut net, &mut Cuts::default(), &s), a as u32);
            }
        }
        assert_eq!((net.pair_from.len(), net.n_vertices()), (pairs, vertices));
    }
}
