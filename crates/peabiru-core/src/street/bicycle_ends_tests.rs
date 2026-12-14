//! Bicycles travel the parts of the street edges at the two ends of a trip
//! as those edges allow (the difference bicycle-end-parts): ridden where a
//! cyclist may ride the direction travelled at `max_lts`, walked (pushed)
//! where not but walking is allowed, ridden where neither is allowed. In
//! the matrices (search and contraction hierarchy), at the origin, at the
//! destination and along one segment, and in the itineraries, which take
//! the matrix's seconds. Checked against a brute force written from the
//! edges' flags on hand-made networks, and against the times of the rule
//! it replaces (both parts ridden whatever the edge allows) where that
//! rule and this one agree: with `max_lts = 4`.

use super::build::network_from_extract;
use super::flags::*;
use super::link::{find_split, Split};
use super::router::{street_travel_time_matrix, travel_time_seconds};
use super::{LtsChange, Mode, RouteParams, Scenario, StreetEngine, StreetNetwork};
use crate::itinerary::{detailed_itineraries_noted, ItineraryParams};
use crate::osm::pbf::{Extract, Tags, Way};
use std::cmp::Reverse;
use std::collections::BinaryHeap;

/// `(lat, lon)` degrees.
type Pt = (f64, f64);

/// Deterministic pseudo-random numbers (xorshift).
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// Ways by hand, `(id, tags, nodes)` with nodes as `(lat, lon)` in 1e-7
/// degrees; every node is a vertex.
/// A way by hand: id, tags, nodes.
type WaySpec = (i64, Vec<(String, String)>, Vec<(i32, i32)>);

fn network(ways: Vec<WaySpec>) -> StreetNetwork {
    let mut pos: Vec<(i32, i32)> = Vec::new();
    let mut out = Vec::new();
    for (id, tags, pts) in ways {
        let nodes = pts
            .into_iter()
            .map(|p| {
                let i = pos.iter().position(|&q| q == p).unwrap_or_else(|| {
                    pos.push(p);
                    pos.len() - 1
                });
                1 + i as i64
            })
            .collect();
        out.push(Way {
            id,
            tags: Tags(tags),
            nodes,
        });
    }
    let node_ids: Vec<i64> = (1..=pos.len() as i64).collect();
    network_from_extract(Extract {
        ref_counts: vec![2; pos.len()],
        member_nodes_present: Vec::new(),
        member_ways_present: Vec::new(),
        lat: pos.iter().map(|p| p.0).collect(),
        lon: pos.iter().map(|p| p.1).collect(),
        node_ids,
        ways: out,
        relations: Vec::new(),
        node_tags: Vec::new(),
        pois: Vec::new(),
    })
}

fn tags(kv: &[(&str, &str)]) -> Vec<(String, String)> {
    kv.iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

/// A 9 x 9 grid of blocks of about 110 m with jittered corners, each block
/// side its own way with a random kind, level of traffic stress, one-way
/// rule and, now and then, no walking or no cycling.
fn mixed_grid(seed: u64) -> StreetNetwork {
    const N: i32 = 9;
    let mut rng = Rng(seed);
    let mut corner = Vec::new();
    for _ in 0..N * N {
        let j = |rng: &mut Rng| (rng.next() % 3000) as i32 - 1500;
        corner.push((j(&mut rng), j(&mut rng)));
    }
    let at = |r: i32, c: i32| {
        let (a, b) = corner[(r * N + c) as usize];
        (r * 10_000 + a, c * 10_000 + b)
    };
    let mut ways = Vec::new();
    let mut id = 1;
    for r in 0..N {
        for c in 0..N {
            for (r2, c2) in [(r + 1, c), (r, c + 1)] {
                if r2 >= N || c2 >= N {
                    continue;
                }
                let kind = [
                    "residential",
                    "secondary",
                    "tertiary",
                    "cycleway",
                    "footway",
                ][(rng.next() % 5) as usize];
                let mut kv = vec![("highway", kind)];
                let lts = ["1", "2", "3", "4"][(rng.next() % 4) as usize];
                if rng.next() % 4 != 0 {
                    kv.push(("lts", lts));
                }
                match rng.next() % 12 {
                    0 | 1 => kv.push(("oneway", "yes")),
                    2 => kv.push(("foot", "no")),
                    3 => kv.push(("bicycle", "no")),
                    4 => kv.extend([("foot", "no"), ("lts", "4")]),
                    _ => {}
                }
                // a geometry point halfway, off the straight line
                let (a, b) = (at(r, c), at(r2, c2));
                let mid = ((a.0 + b.0) / 2 + 700, (a.1 + b.1) / 2 - 500);
                ways.push((id, tags(&kv), vec![a, mid, b]));
                id += 1;
            }
        }
    }
    network(ways)
}

fn points(n: usize, seed: u64) -> Vec<Pt> {
    let mut rng = Rng(seed);
    (0..n)
        .map(|_| (-0.0005 + 0.0085 * rng.unit(), -0.0005 + 0.0085 * rng.unit()))
        .collect()
}

/// Speeds as the search holds them.
struct Sp {
    walk: f32,
    bike: f32,
    walk_mms: i32,
    bike_mms: i32,
}

impl Sp {
    fn new(walk_kmh: f64, bike_kmh: f64) -> Self {
        let walk = (walk_kmh * 5.0 / 18.0) as f32;
        let bike = (bike_kmh * 5.0 / 18.0) as f32;
        Sp {
            walk,
            bike,
            walk_mms: (walk * 1000.0) as i32,
            bike_mms: (bike * 1000.0) as i32,
        }
    }
}

/// Whether a cyclist rides a directed edge with these flags at `max_lts`
/// (`Some(true)`), walks it (`Some(false)`), or neither (`None`), written
/// out from the flags again.
fn rides(flags: u32, max_lts: i32) -> Option<bool> {
    let lts = if flags & BIKE_LTS_4 != 0 {
        4
    } else if flags & BIKE_LTS_3 != 0 {
        3
    } else if flags & BIKE_LTS_2 != 0 {
        2
    } else {
        1
    };
    if flags & ALLOWS_BIKE != 0 && (max_lts == 4 || lts <= max_lts) {
        Some(true)
    } else if flags & ALLOWS_PEDESTRIAN != 0 {
        Some(false)
    } else {
        None
    }
}

/// Seconds by bicycle from `o` to `d` by brute force: Dijkstra over the
/// vertices with each edge's whole traversal, the two parts of the origin's
/// edge as start times, and the destination reached from either end of its
/// edge; when both meet one edge, straight along it where that direction
/// is ridden, and the faster of that and the route through the ends where
/// it is walked. `old`: the rule this change replaced (both parts at the
/// cycling speed whatever the edge allows; along one edge straight at the
/// cycling speed).
fn brute(
    net: &StreetNetwork,
    o: &Split,
    d: &Split,
    sp: &Sp,
    max_lts: i32,
    old: bool,
) -> Option<i64> {
    let ride_end = |e: usize| old || rides(net.edge_flags[e], max_lts).unwrap_or(true);
    let mms = |e: usize| {
        if ride_end(e) {
            sp.bike_mms
        } else {
            sp.walk_mms
        }
    };
    let speed = |e: usize| if ride_end(e) { sp.bike } else { sp.walk };
    let off_o = o.distance_to_edge_mm / sp.walk_mms;
    let off_d = i64::from(d.distance_to_edge_mm / sp.walk_mms);
    // along one edge: the seconds, and whether that direction is ridden
    let along = |o: &Split| -> Option<(i64, bool)> {
        (d.edge == o.edge).then(|| {
            let e = if d.distance0_mm >= o.distance0_mm {
                o.edge
            } else {
                o.edge + 1
            } as usize;
            let a = (o.distance0_mm - d.distance0_mm).abs();
            (i64::from(off_o + a / mms(e)) + off_d, ride_end(e))
        })
    };
    if let Some((t, true)) = along(o) {
        return Some(t);
    }
    let n = net.n_vertices();
    let mut t = vec![i64::MAX; n];
    let mut heap = BinaryHeap::new();
    let fwd = o.edge as usize;
    for (e, v, part) in [
        (fwd + 1, o.vertex0, o.distance0_mm),
        (fwd, o.vertex1, o.distance1_mm),
    ] {
        let s = i64::from(((part / 1000) as f32 / speed(e)) as i32 + off_o);
        if s < t[v as usize] {
            t[v as usize] = s;
            heap.push(Reverse((s, v as usize)));
        }
    }
    while let Some(Reverse((s, v))) = heap.pop() {
        if s > t[v] {
            continue;
        }
        for &e in net.out_edges(v) {
            let e = e as usize;
            let sp_e = match rides(net.edge_flags[e], max_lts) {
                Some(true) => sp.bike,
                Some(false) => sp.walk,
                None => continue,
            };
            let len = net.pair_length_mm[e / 2];
            let step = (f64::from(len) / 1000.0 / f64::from(sp_e)).ceil() as i64;
            let w = net.edge_to(e);
            if s + step.max(1) < t[w] {
                t[w] = s + step.max(1);
                heap.push(Reverse((t[w], w)));
            }
        }
    }
    let mut best = along(o).map_or(i64::MAX, |a| a.0);
    for (e, v, part) in [
        (d.edge as usize, d.vertex0, d.distance0_mm),
        (d.edge as usize + 1, d.vertex1, d.distance1_mm),
    ] {
        if t[v as usize] != i64::MAX {
            best = best.min(t[v as usize] + i64::from(part / mms(e)) + off_d);
        }
    }
    (best != i64::MAX).then_some(best)
}

fn route_params(max_lts: i32, engine: StreetEngine, n_threads: usize) -> RouteParams {
    RouteParams {
        max_lts,
        max_trip_duration: 600,
        engine,
        n_threads,
        ..RouteParams::default()
    }
}

fn seconds(net: &StreetNetwork, o: &[Pt], d: &[Pt], p: &RouteParams) -> Vec<Vec<Option<i64>>> {
    travel_time_seconds(net, o, d, Mode::Bicycle, p, |_, t| {
        t.map_or(vec![None; d.len()], |t| {
            t.iter()
                .map(|&s| (s != i32::MAX).then_some(i64::from(s)))
                .collect()
        })
    })
    .unwrap()
}

/// On mixed grids, for every highest level of traffic stress: the seconds
/// of the matrix's search are the brute force's for every pair, the
/// minutes of the search and of the contraction hierarchy are those
/// seconds' (with one thread and with three), and with `max_lts = 4` they
/// are the old rule's. Pairs where the rule walks a part are many.
#[test]
fn bicycle_matrices_equal_a_brute_force_of_the_end_parts() {
    let sp = Sp::new(3.6, 12.0);
    let mut walked_pairs = 0;
    let mut along_pairs = 0;
    for seed in [3u64, 17, 99] {
        let net = mixed_grid(seed);
        let pts = points(70, seed + 1);
        let splits: Vec<Option<Split>> = pts
            .iter()
            .map(|p| find_split(&net, p.0, p.1, Mode::Bicycle, &mut Vec::new()))
            .collect();
        assert!(splits.iter().filter(|s| s.is_some()).count() > 60);
        for max_lts in 1..=4 {
            let secs = seconds(
                &net,
                &pts,
                &pts,
                &route_params(max_lts, StreetEngine::Search, 1),
            );
            let mut want_min = Vec::new();
            for (i, so) in splits.iter().enumerate() {
                for (j, sd) in splits.iter().enumerate() {
                    let want = match (so, sd) {
                        (Some(so), Some(sd)) => brute(&net, so, sd, &sp, max_lts, false),
                        _ => None,
                    };
                    assert_eq!(secs[i][j], want, "seed {seed} lts {max_lts} pair {i} {j}");
                    if let (Some(so), Some(sd), Some(w)) = (so, sd, want) {
                        let old = brute(&net, so, sd, &sp, max_lts, true).unwrap();
                        assert!(w >= old || so.edge == sd.edge, "{w} below {old}");
                        if max_lts == 4 {
                            assert_eq!(w, old, "seed {seed} pair {i} {j}");
                        }
                        walked_pairs += i32::from(w > old);
                        along_pairs += i32::from(so.edge == sd.edge);
                    }
                    want_min.push(want.map(|s| s / 60).filter(|&m| m <= 600).map(|m| m as u32));
                }
            }
            for engine in [StreetEngine::Search, StreetEngine::Hierarchy] {
                for threads in [1, 3] {
                    let p = route_params(max_lts, engine, threads);
                    let m = street_travel_time_matrix(&net, &pts, &pts, Mode::Bicycle, &p).unwrap();
                    assert_eq!(m.as_slice(), &want_min[..], "{engine:?} lts {max_lts}");
                }
            }
        }
    }
    assert!(walked_pairs > 2000, "{walked_pairs}");
    assert!(along_pairs > 0);
}

/// The itineraries of the same grids take the matrix's seconds, to the
/// second the two round the part of the edge at the destination by.
#[test]
fn bicycle_itineraries_take_the_matrix_seconds() {
    for seed in [3u64, 17] {
        let net = mixed_grid(seed);
        let pts = points(40, seed + 7);
        for max_lts in [1, 2, 3] {
            let secs = seconds(
                &net,
                &pts,
                &pts,
                &route_params(max_lts, StreetEngine::Search, 1),
            );
            let p = ItineraryParams {
                mode: Mode::Bicycle,
                max_lts,
                max_bike_time: 600,
                max_trip_duration: 600,
                n_threads: 1,
                ..ItineraryParams::default()
            };
            let n = pts.len();
            let o: Vec<Pt> = (0..n * n).map(|k| pts[k / n]).collect();
            let d: Vec<Pt> = (0..n * n).map(|k| pts[k % n]).collect();
            let (its, _) = detailed_itineraries_noted(&net, None, &o, &d, &p).unwrap();
            let mut compared = 0;
            for (k, it) in its.iter().enumerate() {
                let m = secs[k / n][k % n];
                match (it.first(), m) {
                    (Some(it), Some(m)) => {
                        let gap = i64::from(it.total_duration_s) - m;
                        assert!(
                            (0..=1).contains(&gap),
                            "seed {seed} lts {max_lts} pair {k}: {gap}"
                        );
                        compared += 1;
                    }
                    (None, None) => {}
                    (it, m) => panic!(
                        "seed {seed} lts {max_lts} pair {k}: {:?} {m:?}",
                        it.map(|i| i.total_duration_s)
                    ),
                }
            }
            assert!(compared > 1000);
        }
    }
}

/// A street of stress 3 (way 1, 1 km west to east) south of a block of
/// residential streets; `extra` adds tags to way 1.
fn street_and_block(extra: &[(&str, &str)]) -> StreetNetwork {
    let mut kv = vec![("highway", "secondary"), ("lts", "3")];
    kv.extend_from_slice(extra);
    block_with(&kv)
}

/// [`street_and_block`] with way 1 tagged `kv`. The other streets have an
/// explicit level of traffic stress 1, so that way 1's level does not
/// spread to them where they meet it; the street to the north is made of
/// 40 short ways, so that the network has the 40 vertices a network keeps.
fn block_with(kv: &[(&str, &str)]) -> StreetNetwork {
    let p = |lat: f64, lon: f64| ((lat * 1e7).round() as i32, (lon * 1e7).round() as i32);
    let res = tags(&[("highway", "residential"), ("lts", "1")]);
    let mut ways = vec![
        (1, tags(kv), vec![p(0.0, 0.0), p(0.0, 0.009)]),
        (2, res.clone(), vec![p(0.0, 0.0), p(0.002, 0.0)]),
        (3, res.clone(), vec![p(0.002, 0.0), p(0.002, 0.009)]),
        (4, res.clone(), vec![p(0.002, 0.009), p(0.0, 0.009)]),
        (5, res.clone(), vec![p(0.002, 0.0), p(0.004, 0.0)]),
    ];
    for k in 0..40 {
        let lon = 0.009 * f64::from(k) / 40.0;
        let next = 0.009 * f64::from(k + 1) / 40.0;
        ways.push((
            600 + i64::from(k),
            res.clone(),
            vec![p(0.004, lon), p(0.004, next)],
        ));
    }
    network(ways)
}

/// On way 1, 300 m from its west end, 11 m south of it.
const ON_STRESS_3: Pt = (-0.0001, 0.0027);
/// On the street to the north.
const ON_RESIDENTIAL: Pt = (0.0041, 0.004);

fn one(net: &StreetNetwork, o: Pt, d: Pt, max_lts: i32) -> i64 {
    seconds(
        net,
        &[o],
        &[d],
        &route_params(max_lts, StreetEngine::Search, 1),
    )[0][0]
        .unwrap()
}

/// The part of way 1 at the destination, at the origin and at both is
/// walked at `max_lts = 2` and ridden at 3, and the times differ by
/// exactly that: the walk of 300 m less the ride of it, as the matrix
/// rounds each (the destination's part `mm / speed_mm_s`, the origin's
/// `(int) (whole metres / speed)`). With no walking on way 1 its parts are
/// ridden at either level.
#[test]
fn a_part_above_max_lts_is_walked_at_either_end() {
    let net = street_and_block(&[]);
    let sp = Sp::new(3.6, 12.0);
    let s = find_split(
        &net,
        ON_STRESS_3.0,
        ON_STRESS_3.1,
        Mode::Bicycle,
        &mut Vec::new(),
    )
    .unwrap();
    assert_eq!(net.pair_way[s.edge as usize / 2], 1);
    assert_eq!(rides(net.edge_flags[s.edge as usize], 2), Some(false));
    let d0 = s.distance0_mm;
    assert!((d0 - 300_000).abs() < 1_000, "{d0}");
    let at_dest = i64::from(d0 / sp.walk_mms - d0 / sp.bike_mms);
    let at_origin =
        i64::from(((d0 / 1000) as f32 / sp.walk) as i32 - ((d0 / 1000) as f32 / sp.bike) as i32);
    assert!(at_dest > 180 && at_origin > 180);
    // the route reaches way 1 by its west end both ways
    let to = one(&net, ON_RESIDENTIAL, ON_STRESS_3, 2) - one(&net, ON_RESIDENTIAL, ON_STRESS_3, 3);
    assert_eq!(to, at_dest);
    let from =
        one(&net, ON_STRESS_3, ON_RESIDENTIAL, 2) - one(&net, ON_STRESS_3, ON_RESIDENTIAL, 3);
    assert_eq!(from, at_origin);
    // both ends on way 1, 300 m and 600 m from its west end: walked
    // along it at max_lts 2 (faster than walking to an end and back)
    let other = (-0.0001, 0.0054);
    let both = one(&net, ON_STRESS_3, other, 2);
    let walk = {
        let mut p = route_params(2, StreetEngine::Search, 1);
        p.max_trip_duration = 600;
        travel_time_seconds(&net, &[ON_STRESS_3], &[other], Mode::Walk, &p, |_, t| {
            t.map(|t| t[0])
        })
        .unwrap()[0]
            .unwrap()
    };
    assert_eq!(both, i64::from(walk));
    assert!(both > one(&net, ON_STRESS_3, other, 3) + 180);
    // no walking on way 1: its parts are ridden whatever the stress
    let net = street_and_block(&[("foot", "no")]);
    assert_eq!(rides(net.edge_flags[s.edge as usize], 2), None);
    for (o, d) in [
        (ON_RESIDENTIAL, ON_STRESS_3),
        (ON_STRESS_3, ON_RESIDENTIAL),
        (ON_STRESS_3, other),
        (other, ON_STRESS_3),
    ] {
        assert_eq!(one(&net, o, d, 2), one(&net, o, d, 3), "{o:?} {d:?}");
    }
}

/// Along one segment, by the direction travelled: way 1 of stress 2
/// eastward and 4 westward (set by hand on its backward edge; R5 gives the
/// two directions of a way different levels only for a cycle lane on one
/// side, and then spreads the highest level of a junction to the streets
/// meeting there), so that at `max_lts = 2` a bicycle rides it eastward
/// and is walked along it westward, unless riding round by an end is
/// faster; the matrix takes the faster of the two, as the itinerary does.
#[test]
fn along_one_segment_the_direction_decides() {
    let mut net = block_with(&[("highway", "secondary"), ("lts", "2")]);
    let k = (0..net.pair_way.len())
        .find(|&k| net.pair_way[k] == 1)
        .unwrap();
    let f = &mut net.edge_flags[2 * k + 1];
    *f = (*f & !LTS_MASK) | BIKE_LTS_4;
    let p = |lat: f64, lon: f64| (lat, lon);
    let sp = Sp::new(3.6, 12.0);
    let (west, east) = (p(-0.0001, 0.004), p(-0.0001, 0.005));
    let near = |q: Pt| find_split(&net, q.0, q.1, Mode::Bicycle, &mut Vec::new()).unwrap();
    let (sw, se) = (near(west), near(east));
    assert_eq!(sw.edge, se.edge);
    assert_eq!(rides(net.edge_flags[sw.edge as usize], 2), Some(true));
    assert_eq!(rides(net.edge_flags[sw.edge as usize + 1], 2), Some(false));
    let along = i64::from((se.distance0_mm - sw.distance0_mm).abs());
    let off = i64::from((sw.distance_to_edge_mm + se.distance_to_edge_mm) / sp.walk_mms);
    // 111 m: ridden eastward, walked westward
    assert_eq!(
        one(&net, west, east, 2),
        off + along / i64::from(sp.bike_mms)
    );
    assert_eq!(
        one(&net, east, west, 2),
        off + along / i64::from(sp.walk_mms)
    );
    assert_eq!(one(&net, east, west, 4), one(&net, west, east, 4));
    // 950 m: westward, riding to the east end, round the block and back
    // along way 1 is faster than walking 950 m
    let (far_w, far_e) = (p(-0.0001, 0.0002), p(-0.0001, 0.0088));
    let (sfw, sfe) = (near(far_w), near(far_e));
    let walk_along = i64::from(
        (sfw.distance_to_edge_mm + sfe.distance_to_edge_mm) / sp.walk_mms
            + (sfe.distance0_mm - sfw.distance0_mm) / sp.walk_mms,
    );
    let t = one(&net, far_e, far_w, 2);
    assert!(t + 120 < walk_along, "{t} against {walk_along}");
    assert_eq!(Some(t), brute(&net, &sfe, &sfw, &sp, 2, false));
    for (o, d) in [(west, east), (east, west), (far_e, far_w), (far_w, far_e)] {
        let ip = ItineraryParams {
            mode: Mode::Bicycle,
            max_lts: 2,
            max_bike_time: 600,
            max_trip_duration: 600,
            n_threads: 1,
            ..ItineraryParams::default()
        };
        let (its, _) = detailed_itineraries_noted(&net, None, &[o], &[d], &ip).unwrap();
        let gap = i64::from(its[0][0].total_duration_s) - one(&net, o, d, 2);
        assert!((0..=1).contains(&gap), "{o:?} {d:?}: {gap}");
    }
}

/// A scenario's levels of traffic stress decide: way 1 brought down to
/// stress 1 by `new_lts` gives the times of a network where it is tagged
/// so, its parts ridden; brought up to 4 on a network tagged 1, walked.
#[test]
fn a_scenario_level_of_traffic_stress_decides_the_end_parts() {
    let pts = [
        ON_STRESS_3,
        ON_RESIDENTIAL,
        (-0.0001, 0.0054),
        (0.0019, 0.006),
    ];
    let tagged_1 = block_with(&[("highway", "secondary"), ("lts", "1")]);
    let stress_3 = street_and_block(&[]);
    for engine in [StreetEngine::Search, StreetEngine::Auto] {
        let plain = route_params(2, engine, 1);
        let mut down = plain.clone();
        down.scenario = Scenario::default();
        down.scenario.lts = LtsChange::ByWay(vec![(1, 1)]);
        let mut up = plain.clone();
        up.scenario = Scenario::default();
        up.scenario.lts = LtsChange::ByWay(vec![(1, 3)]);
        let m = |net: &StreetNetwork, p: &RouteParams| seconds(net, &pts, &pts, p);
        assert_eq!(m(&stress_3, &down), m(&tagged_1, &plain));
        assert_eq!(m(&tagged_1, &up), m(&stress_3, &plain));
        assert_ne!(m(&stress_3, &plain), m(&tagged_1, &plain));
    }
}

/// On the Porto Alegre sample (its street network): from 25 origins to 80 destinations of a jittered grid, the
/// matrix's seconds are the brute force's at `max_lts` 2 and 4 (at 4, the
/// old rule's), the hierarchy gives the search's minutes, and the
/// itineraries take the matrix's seconds to the second; about a third of
/// the points meet a street their cyclist may not ride at `max_lts = 2`.
#[test]
fn porto_alegre_bicycle_times_follow_the_end_parts() {
    let Some(dir) = crate::sample_data::poa() else {
        return;
    };
    let net = super::build::build_network(
        format!("{dir}/poa_osm.pbf"),
        &crate::street::BuildOptions::default(),
    )
    .unwrap();
    let net = &net;
    let mut rng = Rng(0x5eed_b1c7);
    let mut pt = || (-30.11 + 0.09 * rng.unit(), -51.24 + 0.11 * rng.unit());
    let o: Vec<Pt> = (0..25).map(|_| pt()).collect();
    let d: Vec<Pt> = (0..80).map(|_| pt()).collect();
    let split = |p: &Pt| find_split(net, p.0, p.1, Mode::Bicycle, &mut Vec::new());
    let so: Vec<Option<Split>> = o.iter().map(split).collect();
    let sd: Vec<Option<Split>> = d.iter().map(split).collect();
    let walked = sd
        .iter()
        .flatten()
        .filter(|s| {
            let e = s.edge as usize;
            rides(net.edge_flags[e], 2) == Some(false)
                || rides(net.edge_flags[e + 1], 2) == Some(false)
        })
        .count();
    let linked = sd.iter().flatten().count();
    assert!(
        walked * 5 > linked && walked * 2 < linked,
        "{walked} of {linked}"
    );
    let sp = Sp::new(3.6, 12.0);
    for max_lts in [2, 4] {
        let p = route_params(max_lts, StreetEngine::Search, 2);
        let secs = seconds(net, &o, &d, &p);
        for (i, a) in so.iter().enumerate() {
            for (j, b) in sd.iter().enumerate() {
                let want = match (a, b) {
                    (Some(a), Some(b)) => brute(net, a, b, &sp, max_lts, false),
                    _ => None,
                };
                assert_eq!(secs[i][j], want, "lts {max_lts} pair {i} {j}");
                if let (Some(a), Some(b), 4) = (a, b, max_lts) {
                    assert_eq!(want, brute(net, a, b, &sp, 4, true), "pair {i} {j}");
                }
            }
        }
        let m = |engine| {
            let mut p = route_params(max_lts, engine, 2);
            p.max_trip_duration = 120;
            street_travel_time_matrix(net, &o, &d, Mode::Bicycle, &p).unwrap()
        };
        assert_eq!(m(StreetEngine::Search), m(StreetEngine::Hierarchy));
        let ip = ItineraryParams {
            mode: Mode::Bicycle,
            max_lts,
            max_bike_time: 600,
            max_trip_duration: 600,
            n_threads: 2,
            ..ItineraryParams::default()
        };
        let (oo, dd): (Vec<Pt>, Vec<Pt>) = (0..o.len() * 8)
            .map(|k| (o[k / 8], d[(k * 7) % d.len()]))
            .unzip();
        let (its, _) = detailed_itineraries_noted(net, None, &oo, &dd, &ip).unwrap();
        for (k, it) in its.iter().enumerate() {
            let m = secs[k / 8][(k * 7) % d.len()];
            if let (Some(it), Some(m)) = (it.first(), m) {
                let gap = i64::from(it.total_duration_s) - m;
                assert!((0..=1).contains(&gap), "lts {max_lts} pair {k}: {gap}");
            }
        }
    }
}

/// What the comparison tools read of each point ([`crate::unstable::bicycle_ends`])
/// bounds the change from the old rule pair by pair, on the mixed grids at
/// every highest level of traffic stress: a time is the old one or later,
/// by at most the origin's extra seconds plus the destination's (along one
/// segment, one second more, or a second earlier by the rounding of a
/// route through an end); where neither point has a walked part, it is
/// the old one. The bound is reached on some pairs.
#[test]
fn the_extra_seconds_of_the_end_parts_bound_the_change() {
    let sp = Sp::new(3.6, 12.0);
    let mut reached = 0;
    for seed in [3u64, 17, 99] {
        let net = mixed_grid(seed);
        let pts = points(70, seed + 1);
        let network = crate::Network::new(net.clone(), crate::TransitLayer::default());
        for max_lts in 1..=4 {
            let ends = crate::unstable::bicycle_ends(
                &network,
                &pts,
                3.6,
                12.0,
                max_lts,
                &Scenario::default(),
            )
            .unwrap();
            let splits: Vec<Option<Split>> = pts
                .iter()
                .map(|p| find_split(&net, p.0, p.1, Mode::Bicycle, &mut Vec::new()))
                .collect();
            for (a, (ea, sa)) in ends.iter().zip(&splits).enumerate() {
                assert_eq!(ea.map(|e| e.pair), sa.map(|s| s.edge / 2));
                let (Some(ea), Some(sa)) = (ea, sa) else {
                    continue;
                };
                assert_eq!(
                    (ea.distance0_mm, ea.distance1_mm, ea.off_street_mm),
                    (sa.distance0_mm, sa.distance1_mm, sa.distance_to_edge_mm)
                );
                for (b, (eb, sb)) in ends.iter().zip(&splits).enumerate() {
                    let (Some(eb), Some(sb)) = (eb, sb) else {
                        continue;
                    };
                    let new = brute(&net, sa, sb, &sp, max_lts, false).unwrap();
                    let old = brute(&net, sa, sb, &sp, max_lts, true).unwrap();
                    let bound = i64::from(ea.origin_extra_s + eb.destination_extra_s);
                    let same = sa.edge == sb.edge;
                    let slack = i64::from(same);
                    assert!(
                        new >= old - slack && new <= old + bound + slack,
                        "seed {seed} lts {max_lts} pair {a} {b}: {old} -> {new}, bound {bound}"
                    );
                    let ridden =
                        |e: &crate::unstable::BicycleEnd| e.forward != 'W' && e.backward != 'W';
                    if ridden(ea) && ridden(eb) {
                        assert_eq!(new, old, "seed {seed} lts {max_lts} pair {a} {b}");
                        assert_eq!(bound, 0);
                    }
                    reached += i32::from(bound > 0 && new == old + bound);
                }
            }
        }
    }
    assert!(reached > 100, "{reached}");
}
