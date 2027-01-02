//! Points and streets where the degrees of longitude are many for the cosine
//! of the latitude (New Zealand, Alaska), and where they start again, at the
//! 180th meridian: points meet the nearest street, and the same town gives
//! the same trips wherever it is.

use super::build::network_from_extract_with;
use super::link::tests::{jittered_grid, Rng};
use super::link::{find_split, find_split_driving};
use super::router::{street_travel_time_matrix, travel_time_seconds};
use super::{Bearing, Mode, RouteParams, StreetNetwork};
use crate::guidance::{driving_directions, DrivingParams, Maneuver};
use crate::inspect::{snap_to_street, SnapParams};
use crate::itinerary::{detailed_itineraries_noted, ItineraryParams};
use crate::matching::{match_trace, MatchParams, Trace};
use crate::osm::pbf::Extract;

/// `(lat, lon)` degrees.
type Pt = (f64, f64);

const MODES: [Mode; 3] = [Mode::Walk, Mode::Bicycle, Mode::Car];
const STEP: f64 = 0.002;
const N: usize = 12;
const SPAN: f64 = STEP * (N - 1) as f64;

/// Latitude, longitude, and a longitude where the town is the same and its
/// stretched longitudes have always fitted.
const TOWNS: [(f64, f64, f64); 4] = [
    (-41.0, 175.0, 20.0),
    (61.0, -150.0, -20.0),
    (62.0, 129.7, 20.0),
    (-77.8, 166.7, 20.0),
];

/// The town with streets that run due east and due north, on which alone the
/// stretched projection finds the nearest place itself.
fn straight_town(lat: f64, lon: f64) -> StreetNetwork {
    let mut ex = jittered_grid(&mut Rng(1), N, lat, lon, STEP);
    let along = |i: f64| i * STEP;
    let corners = (0..N * N).map(|i| (along((i / N) as f64), along((i % N) as f64)));
    let thirds = (0..N * (N - 1) * 2).map(|i| (i / (N - 1), (i % (N - 1)) as f64));
    let thirds = thirds.flat_map(|(line, block)| {
        let places = [1.0, 2.0].map(|t| along(block + t / 3.0));
        let across = along((line % N) as f64);
        places.map(|x| if line < N { (across, x) } else { (x, across) })
    });
    let fixed = |d: f64| (d * 1e7).round() as i32;
    let all: Vec<Pt> = corners.chain(thirds).collect();
    assert_eq!(all.len(), ex.node_ids.len());
    ex.lat = all.iter().map(|p| fixed(lat + p.0)).collect();
    ex.lon = all.iter().map(|p| fixed(lon + p.1)).collect();
    network_from_extract_with(ex, true)
}

/// The streets of a town of `N` by `N` junctions, each with a name.
fn streets(lat: f64, lon: f64) -> Extract {
    let mut ex = jittered_grid(&mut Rng(0x5eed), N, lat, lon, STEP);
    for way in &mut ex.ways {
        let name = format!("Street {}", way.id);
        way.tags.0.push(("name".into(), name));
    }
    ex
}

fn town(lat: f64, lon: f64) -> StreetNetwork {
    network_from_extract_with(streets(lat, lon), true)
}

/// Places in the town and around it, from its south-west corner.
fn places(n: usize, seed: u64) -> Vec<Pt> {
    let mut rng = Rng(seed);
    let mut along = || rng.unit() * (SPAN + 0.002) - 0.001;
    (0..n).map(|_| (along(), along())).collect()
}

fn at(lat: f64, lon: f64, places: &[Pt]) -> Vec<Pt> {
    places.iter().map(|p| (lat + p.0, lon + p.1)).collect()
}

/// Metres from a point to the nearest place of any street, by arithmetic of
/// its own: on a plane around the point.
fn metres_to_streets(net: &StreetNetwork, p: Pt) -> f64 {
    let m = 111_111.111;
    let plane = |(lat, lon): (i32, i32)| {
        let east = (f64::from(lon) / 1e7 - p.1) * m * p.0.to_radians().cos();
        (east, (f64::from(lat) / 1e7 - p.0) * m)
    };
    let mut best = f64::INFINITY;
    for k in 0..net.pair_from.len() {
        let line: Vec<(f64, f64)> = net.pair_points(k).map(plane).collect();
        for w in line.windows(2) {
            let (dx, dy) = (w[1].0 - w[0].0, w[1].1 - w[0].1);
            let t = -(w[0].0 * dx + w[0].1 * dy) / (dx * dx + dy * dy);
            let t = t.clamp(0.0, 1.0);
            best = best.min((w[0].0 + t * dx).hypot(w[0].1 + t * dy));
        }
    }
    best
}

#[test]
fn points_meet_the_nearest_street_at_any_longitude() {
    for (lat, lon, _) in TOWNS {
        let net = straight_town(lat, lon);
        let scratch = &mut Vec::new();
        for p in at(lat, lon, &places(300, 7)) {
            let nearest = metres_to_streets(&net, p);
            let is_nearest = |metres: f64, what: &str| {
                let more = metres - nearest;
                assert!(more.abs() < 0.1, "{what} at {p:?}: {more} m farther");
            };
            for mode in MODES {
                let split = find_split(&net, p.0, p.1, mode, scratch).expect("a street");
                is_nearest(f64::from(split.distance_to_edge_mm) / 1000.0, "a point");
            }
            let split = find_split_driving(&net, p.0, p.1, scratch).expect("a street");
            is_nearest(f64::from(split.distance_to_edge_mm) / 1000.0, "a drive");
            // the place, and how far along the street it is
            let snap = |s: &SnapParams| snap_to_street(&net, p.0, p.1, s).unwrap();
            let place = snap(&SnapParams::default()).expect("a street");
            let (off, scale) = (place.distance_m, 1.0 / 1.0006);
            assert!((off * scale - nearest).abs() < 0.3 + off * 0.01, "{p:?}");
            let bearing = Some(Bearing::new(place.bearing));
            let moving = SnapParams { bearing };
            let there = snap(&moving).expect("a street");
            assert!(there.bearing_agrees, "{p:?}");
            assert!(there.distance_m <= off + 30.0, "{p:?}: {there:?}");
        }
    }
}

/// The same with streets in every direction: the places are those at the
/// other longitude.
#[test]
fn points_meet_the_same_place_at_any_longitude() {
    for (lat, lon, other) in TOWNS {
        let nets = [lon, other].map(|lon| town(lat, lon));
        let places = places(500, 23);
        let points = [lon, other].map(|lon| at(lat, lon, &places));
        let scratch = &mut Vec::new();
        for (&p, &q) in points[0].iter().zip(&points[1]) {
            for mode in MODES {
                let here = find_split(&nets[0], p.0, p.1, mode, scratch).expect("a street");
                let there = find_split(&nets[1], q.0, q.1, mode, scratch).expect("a street");
                assert_eq!((here.edge, here.seg), (there.edge, there.seg), "{p:?}");
                let apart = here.distance0_mm - there.distance0_mm;
                assert!(apart.abs() < 200, "{p:?}: {here:?} and {there:?}");
                let apart = here.distance_to_edge_mm - there.distance_to_edge_mm;
                assert!(apart.abs() < 200, "{p:?}: {here:?} and {there:?}");
            }
        }
    }
}

/// The seconds, the minutes, the directions and the matched traces of the
/// same places in the same town at two longitudes. Places are kept to 1e-7
/// degrees, so that a second may fall on the other side of rounding.
#[test]
fn a_town_gives_the_same_trips_at_any_longitude() {
    for (lat, lon, other) in TOWNS {
        let nets = [lon, other].map(|lon| town(lat, lon));
        let places = places(40, 99);
        let points = [lon, other].map(|lon| at(lat, lon, &places));
        for mode in MODES {
            let params = RouteParams::default();
            let seconds = |i: usize| {
                let (net, p) = (&nets[i], &points[i]);
                let row = |_, times: Option<&[i32]>| times.expect("a street").to_vec();
                travel_time_seconds(net, p, p, mode, &params, row).unwrap()
            };
            let (here, there) = (seconds(0).concat(), seconds(1).concat());
            for (a, b) in here.iter().zip(&there) {
                assert!(*a < i32::MAX && (a - b).abs() <= 2, "{mode:?}: {a} and {b}");
            }
            let minutes = |i: usize| {
                let (net, p) = (&nets[i], &points[i]);
                street_travel_time_matrix(net, p, p, mode, &params).unwrap()
            };
            let (here, there) = (minutes(0).into_vec(), minutes(1).into_vec());
            for (a, b) in here.iter().zip(&there) {
                let (a, b) = (a.expect("a trip"), b.expect("a trip"));
                assert!(a.abs_diff(b) <= 1, "{mode:?}: {a} and {b} minutes");
            }
        }

        let back: Vec<Vec<Pt>> = points.iter().map(|p| p[1..].to_vec()).collect();
        let directions = [0, 1].map(|i| {
            let p = DrivingParams::default();
            let from = &points[i][..back[i].len()];
            driving_directions(&nets[i], from, &back[i], &p).unwrap()
        });
        let told = |m: &Maneuver| (m.r#type, m.modifier, m.name.clone());
        let mut same = 0;
        for (a, b) in directions[0].iter().zip(&directions[1]) {
            assert!(a.len() >= 2 && b.len() >= 2, "a trip without directions");
            let total = |t: &[Maneuver]| t.iter().map(|m| m.duration).sum::<i32>();
            assert!((total(a) - total(b)).abs() <= 2, "{a:?}\n{b:?}");
            same += usize::from(a.iter().map(told).eq(b.iter().map(told)));
        }
        // (of two ways as fast one may be told here and the other there)
        assert!(same * 10 >= directions[0].len() * 9, "{same}");

        // along the lines of the directions, some metres beside them
        let traces = |i: usize| -> Vec<Trace> {
            let east = [lon, other][i] - other + 3e-5;
            let beside = |p: &[f64; 2]| (p[1] + 3e-5, p[0] + east);
            let trace = |(k, t): (usize, &Vec<Maneuver>)| {
                let line = t.iter().flat_map(|m| m.geometry.iter());
                Trace::new(k.to_string(), line.map(beside).collect())
            };
            directions[1].iter().enumerate().map(trace).collect()
        };
        let matched =
            [0, 1].map(|i| match_trace(&nets[i], &traces(i), &MatchParams::default()).unwrap());
        for (a, b) in matched[0].iter().zip(&matched[1]) {
            assert_eq!(a.stretches.len(), 1, "trace {} is in parts", a.id);
            let (a, b) = (&a.stretches[0], &b.stretches[0]);
            assert!(a.matched && b.matched);
            assert_eq!(a.edge_ids, b.edge_ids);
            assert!((a.distance - b.distance).abs() <= 1);
        }
    }
}

/// Two towns on either side of the 180th meridian, with the streets that
/// `across` makes of the nodes at the ends of the sixth street of each: the
/// node of the western town, that of the eastern one and a number for more.
fn at_the_180th(across: impl Fn(&mut Extract, [i64; 2])) -> StreetNetwork {
    const SHIFT: i64 = 1_000_000;
    let mut all = streets(-16.8, 179.999 - SPAN);
    let mut east = streets(-16.8, -179.999);
    for w in &mut east.ways {
        w.id += SHIFT;
        w.nodes.iter_mut().for_each(|n| *n += SHIFT);
    }
    all.node_ids
        .extend(east.node_ids.iter().map(|id| id + SHIFT));
    all.lat.append(&mut east.lat);
    all.lon.append(&mut east.lon);
    all.ref_counts.append(&mut east.ref_counts);
    all.ways.append(&mut east.ways);
    let row = 5 * N as i64;
    across(&mut all, [row + N as i64, SHIFT + row + 1]);
    network_from_extract_with(all, false)
}

fn add_street(ex: &mut Extract, id: i64, nodes: Vec<i64>) {
    ex.ways.push(crate::osm::pbf::Way {
        id,
        tags: crate::osm::pbf::Tags(vec![("highway".into(), "residential".into())]),
        nodes,
    });
}

const WEST: Pt = (-16.795, 179.985);
const EAST: Pt = (-16.785, -179.985);

/// The ways of OpenStreetMap end at the meridian, those of one side at 180
/// degrees and those of the other at -180: the streets are apart. A point
/// meets those of its own side, and no trip goes across.
#[test]
fn streets_on_either_side_of_the_180th_meridian_are_apart() {
    let net = at_the_180th(|ex, [west, east]| {
        let lat = ex.lat[ex.node_ids.iter().position(|&id| id == west).unwrap()];
        for (id, lon, to) in [(5_000, 1_800_000_000, west), (6_000, -1_800_000_000, east)] {
            ex.node_ids.push(id);
            ex.lat.push(lat);
            ex.lon.push(lon);
            ex.ref_counts.push(1);
            add_street(ex, id, vec![to, id]);
        }
    });
    let scratch = &mut Vec::new();
    let mut rng = Rng(3);
    for side in [1.0, -1.0] {
        for _ in 0..300 {
            let p = (
                -16.8 + rng.unit() * SPAN,
                side * (180.0 - rng.unit() * SPAN),
            );
            for mode in MODES {
                let split = find_split(&net, p.0, p.1, mode, scratch).expect("a street");
                assert!(
                    f64::from(split.fixed_lon) * side > 1.7e9,
                    "{p:?}: {split:?}"
                );
                let metres = f64::from(split.distance_to_edge_mm) / 1000.0;
                assert!(metres < metres_to_streets(&net, p) * 1.2 + 0.1, "{p:?}");
            }
        }
    }
    let params = RouteParams::default();
    for mode in MODES {
        let p = [WEST, EAST];
        let minutes = street_travel_time_matrix(&net, &p, &p, mode, &params).unwrap();
        assert_eq!(minutes.as_slice()[1..3], [None, None]);
        assert!(minutes.get(0, 0).is_some() && minutes.get(1, 1).is_some());
        // and the itineraries, whose search has an estimate of what is left
        let params = ItineraryParams {
            mode,
            ..ItineraryParams::default()
        };
        let (from, to) = ([WEST, EAST, WEST, EAST], [EAST, WEST, WEST, EAST]);
        let trips = detailed_itineraries_noted(&net, None, &from, &to, &params);
        let trips = trips.unwrap().0;
        assert!(trips[0].is_empty() && trips[1].is_empty(), "{mode:?}");
        assert!(!trips[2].is_empty() && !trips[3].is_empty(), "{mode:?}");
    }
}

/// A street drawn across the meridian in one piece goes, by its coordinates,
/// round the world: no point meets it, wherever on its way, the points near
/// it meet the nearest of the others, and the index is no larger.
#[test]
fn no_point_meets_a_street_drawn_across_the_180th_meridian() {
    let net = at_the_180th(|ex, [west, east]| add_street(ex, 7_000, vec![west, east]));
    let apart = at_the_180th(|_, _| ());
    let k = net.pair_way.iter().position(|&id| id == 7_000).unwrap();
    // (the length is that of the way across)
    assert!(net.pair_length_mm[k] < 400_000, "{}", net.pair_length_mm[k]);
    let line = net.pair_points(k).next().unwrap();
    let scratch = &mut Vec::new();
    for lon in [-170.0, -60.0, 0.0, 90.0, 179.9] {
        for mode in MODES {
            let split = find_split(&net, f64::from(line.0) / 1e7, lon, mode, scratch);
            assert_eq!(split, None, "{lon}");
        }
    }
    for lon in [179.9985, 179.9999, -179.9999, -179.9985] {
        for lat in [-16.7895, -16.7901, -16.7905] {
            for mode in MODES {
                let split = find_split(&net, lat, lon, mode, scratch).expect("a street");
                assert_ne!(net.pair_way[split.edge as usize / 2], 7_000);
                let without = find_split(&apart, lat, lon, mode, scratch).expect("a street");
                assert_eq!(split.fixed_lon, without.fixed_lon);
                assert_eq!(split.distance_to_edge_mm, without.distance_to_edge_mm);
            }
        }
    }
}
