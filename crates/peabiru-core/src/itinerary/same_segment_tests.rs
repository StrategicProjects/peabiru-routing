//! A direct trip between two points on the same street segment goes
//! straight along it, as the travel-time matrices take it, when the mode
//! may travel along the segment that way and that is faster than reaching
//! the destination from an end of the segment (to a corner and back, which
//! is all R5's point-to-point search can do). On a network made by hand
//! (one long street segment) and on the Porto Alegre sample.

use super::{detailed_itineraries_noted, Itinerary, ItineraryParams};
use crate::osm::pbf::{Extract, Tags, Way};
use crate::street::build::network_from_extract;
use crate::street::flags::*;
use crate::street::link::{find_split, Split};
use crate::street::p2p::{Req, Router};
use crate::street::router::{street_seconds, travel_time_seconds};
use crate::street::{Mode, RouteParams, StreetNetwork};

/// `(lat, lon)` degrees.
type Pt = (f64, f64);

/// A way by hand: id, tags, nodes.
type WaySpec<'a> = (i64, Vec<(&'a str, &'a str)>, Vec<(i32, i32)>);

/// Ways by hand: id, tags, nodes `(lat, lon)` in 1e-7 degrees. A node is a
/// vertex where two ways meet and at the ends of a way; the inner nodes of
/// a single way are points of its edge's geometry.
fn extract(ways: Vec<WaySpec>) -> Extract {
    let mut pos: Vec<(i32, i32)> = Vec::new();
    let mut refs: Vec<u32> = Vec::new();
    let mut out = Vec::new();
    for (id, kv, pts) in ways {
        let n = pts.len();
        let mut nodes = Vec::new();
        for (k, p) in pts.into_iter().enumerate() {
            let i = match pos.iter().position(|&q| q == p) {
                Some(i) => i,
                None => {
                    pos.push(p);
                    refs.push(0);
                    pos.len() - 1
                }
            };
            refs[i] += if k == 0 || k + 1 == n { 2 } else { 1 };
            nodes.push(1 + i as i64);
        }
        out.push(Way {
            id,
            tags: Tags(
                kv.iter()
                    .map(|(k, v)| (k.to_string(), v.to_string()))
                    .collect(),
            ),
            nodes,
        });
    }
    let node_ids: Vec<i64> = (1..=pos.len() as i64).collect();
    let mut present: Vec<i64> = out.iter().map(|w| w.id).collect();
    present.sort_unstable();
    Extract {
        ref_counts: refs,
        member_nodes_present: node_ids.clone(),
        member_ways_present: present,
        lat: pos.iter().map(|p| p.0).collect(),
        lon: pos.iter().map(|p| p.1).collect(),
        node_ids,
        ways: out,
        relations: Vec::new(),
        node_tags: Vec::new(),
        pois: Vec::new(),
    }
}

/// Near the equator (1e-3 degrees is about 111 m): way 1, a straight
/// street 2.2 km long from west to east with the tags `street`, one edge
/// with a geometry point every 222 m; a parallel residential street 222 m
/// north of it, in 40 short ways (so that the piece has the 40 vertices a
/// network keeps), and residential streets joining the two at both ends.
fn long_street(street: &[(&str, &str)]) -> StreetNetwork {
    let p = |lat: f64, lon: f64| ((lat * 1e7).round() as i32, (lon * 1e7).round() as i32);
    let res = vec![("highway", "residential")];
    let mut ways = vec![(
        1,
        street.to_vec(),
        (0..=10).map(|k| p(0.0, 0.002 * f64::from(k))).collect(),
    )];
    for k in 0..40 {
        let lon = 0.0005 * f64::from(k);
        ways.push((
            100 + i64::from(k),
            res.clone(),
            vec![p(0.002, lon), p(0.002, lon + 0.0005)],
        ));
    }
    ways.push((2, res.clone(), vec![p(0.0, 0.0), p(0.002, 0.0)]));
    ways.push((3, res, vec![p(0.0, 0.02), p(0.002, 0.02)]));
    network_from_extract(extract(ways))
}

/// The two points of the tests, 11 m south of way 1, 1.1 km apart along it.
const WEST: Pt = (-0.0001, 0.005);
const EAST: Pt = (-0.0001, 0.015);

fn params(mode: Mode) -> ItineraryParams {
    ItineraryParams {
        mode,
        max_walk_time: 240,
        max_bike_time: 240,
        max_car_time: 240,
        max_trip_duration: 240,
        n_threads: 1,
        osm_link_ids: true,
        ..ItineraryParams::default()
    }
}

fn direct(net: &StreetNetwork, o: Pt, d: Pt, p: &ItineraryParams) -> Itinerary {
    let (mut its, _) = detailed_itineraries_noted(net, None, &[o], &[d], p).unwrap();
    let mut its = its.pop().unwrap();
    assert_eq!(its.len(), 1);
    let it = its.pop().unwrap();
    assert_eq!(it.legs.len(), 1);
    it
}

fn split(net: &StreetNetwork, p: Pt, mode: Mode) -> Split {
    find_split(net, p.0, p.1, mode, &mut Vec::new()).expect("linked")
}

/// The seconds of R5's search from `o` to `d` (through an end of the
/// segment), with the walk off the street at `d`.
fn by_the_ends(net: &StreetNetwork, o: &Split, d: &Split, mode: Mode, req: Req) -> Option<i32> {
    let mut r = Router::new(net, mode, req, false);
    r.time_limit = 4 * 3600;
    r.set_origin_split(*o);
    r.set_destination(*d);
    r.route();
    let last = r.final_state(d)?;
    Some(r.states[last as usize].dur + d.distance_to_edge_mm / ((req.walk * 1000.0) as i32))
}

/// `(lon, lat)` of a split point, as the line has it.
fn point(s: &Split) -> [f64; 2] {
    [f64::from(s.fixed_lon) / 1e7, f64::from(s.fixed_lat) / 1e7]
}

/// On foot and by car on a street both may use in both directions: the
/// itinerary goes straight along the segment, in the matrix's seconds; its
/// line is the piece of the segment between the two points (the geometry
/// points between them included), its ways and edges the segment's, its
/// distance the piece and the walks off the street. In both directions.
#[test]
fn straight_along_the_segment_in_the_matrix_time() {
    let net = long_street(&[("highway", "residential"), ("maxspeed", "30")]);
    for mode in [Mode::Walk, Mode::Car] {
        for (o, d) in [(WEST, EAST), (EAST, WEST)] {
            let p = params(mode);
            let (so, sd) = (split(&net, o, mode), split(&net, d, mode));
            assert_eq!(so.edge, sd.edge, "both on way 1");
            assert_eq!(net.pair_way[so.edge as usize / 2], 1);
            let it = direct(&net, o, d, &p);
            let leg = &it.legs[0];
            let matrix = street_seconds(&net, o, d, mode).unwrap();
            assert_eq!(i64::from(it.total_duration_s), matrix, "{mode:?} {o:?}");
            let ends = by_the_ends(&net, &so, &sd, mode, p.req()).unwrap();
            assert!(
                ends > it.total_duration_s + 60,
                "{mode:?}: {ends} s by the ends"
            );
            // the line: the two split points and the four geometry points
            // between them, west to east or east to west
            let east = o == WEST;
            let mut want = vec![point(&so)];
            let mids: Vec<[f64; 2]> = (3..=7).map(|k| [0.002 * f64::from(k), 0.0]).collect();
            if east {
                want.extend(mids.iter().filter(|q| q[0] > 0.005 && q[0] < 0.015));
            } else {
                want.extend(mids.iter().rev().filter(|q| q[0] > 0.005 && q[0] < 0.015));
            }
            want.push(point(&sd));
            assert_eq!(leg.geometry.len(), 7);
            for (a, b) in leg.geometry.iter().zip(&want) {
                assert!((a[0] - b[0]).abs() < 1e-9 && (a[1] - b[1]).abs() < 1e-9);
            }
            assert_eq!(leg.osm_ids, vec![1]);
            let edge = if east { so.edge } else { so.edge + 1 };
            assert_eq!(leg.edge_ids, vec![edge]);
            // 1,111.6 m along, 11.1 m off the street at each end
            let along = (sd.distance0_mm - so.distance0_mm).abs();
            let want_m = f64::from(along + so.distance_to_edge_mm + sd.distance_to_edge_mm) / 1e3;
            assert!(
                (f64::from(it.total_distance) - want_m).abs() <= 2.0,
                "{} m against {want_m}",
                it.total_distance
            );
            assert_eq!(leg.mode, mode.r5_name());
        }
    }
}

/// A car may drive along a one-way street with its direction only. Car
/// points never link to a one-way street (a car links to a segment it may
/// drive both ways, as in R5, so a car itinerary never meets the case); the
/// rule is checked on splits linked on foot, which may walk it both ways,
/// and for the itinerary by car between two points near it, which link to
/// other streets and take the route the search finds.
#[test]
fn a_one_way_street_is_driven_with_its_direction_only() {
    let net = long_street(&[("highway", "residential"), ("oneway", "yes")]);
    let req = params(Mode::Car).req();
    let (sw, se) = (split(&net, WEST, Mode::Walk), split(&net, EAST, Mode::Walk));
    assert_eq!(sw.edge, se.edge);
    assert!(net.edge_flags[sw.edge as usize] & ALLOWS_CAR != 0);
    assert!(net.edge_flags[sw.edge as usize + 1] & ALLOWS_CAR == 0);
    let r = Router::new(&net, Mode::Car, req, false);
    let with = r.along_segment(&sw, &se).expect("with the direction");
    assert_eq!((with.edge, with.mode), (sw.edge, Mode::Car));
    assert_eq!(r.along_segment(&se, &sw), None, "against it");
    // the car points link elsewhere, and the itinerary is the search's
    for (o, d) in [(WEST, EAST), (EAST, WEST)] {
        let (so, sd) = (split(&net, o, Mode::Car), split(&net, d, Mode::Car));
        assert_ne!(net.pair_way[so.edge as usize / 2], 1);
        let it = direct(&net, o, d, &params(Mode::Car));
        if so.edge != sd.edge {
            let ends = by_the_ends(&net, &so, &sd, Mode::Car, req).unwrap();
            assert_eq!(it.total_duration_s, ends);
        }
    }
    // on foot the street is walked both ways, straight along
    for (o, d) in [(WEST, EAST), (EAST, WEST)] {
        let it = direct(&net, o, d, &params(Mode::Walk));
        assert_eq!(
            i64::from(it.total_duration_s),
            street_seconds(&net, o, d, Mode::Walk).unwrap()
        );
        assert_eq!(it.legs[0].osm_ids, vec![1]);
    }
}

/// A bicycle rides along the segment where it may ride it (permission and
/// level of traffic stress) and is walked along it where it may not but
/// walking is allowed, at the walking speed, as the matrix times it (the
/// difference bicycle-end-parts). The search's route through an end of
/// the segment walks its partial edges there too, so the trip is the faster
/// of the two, in the matrix's seconds. Where walking is not allowed
/// either, the bicycle is ridden along the segment, as the matrix rides it.
#[test]
fn a_bicycle_rides_where_it_may_and_is_walked_where_it_may_not() {
    // level of traffic stress 3, above the default highest of 2
    let net = long_street(&[("highway", "residential"), ("lts", "3")]);
    let p = params(Mode::Bicycle);
    let (west, east) = ((-0.0001, 0.0095), (-0.0001, 0.0105));
    let (so, sd) = (
        split(&net, west, Mode::Bicycle),
        split(&net, east, Mode::Bicycle),
    );
    assert_eq!(so.edge, sd.edge);
    assert!(net.edge_flags[so.edge as usize] & BIKE_LTS_3 != 0);
    let r = Router::new(&net, Mode::Bicycle, p.req(), false);
    assert_eq!(r.along_segment(&so, &sd).map(|a| a.mode), Some(Mode::Walk));
    let seconds = |net: &StreetNetwork, o: Pt, d: Pt, max_lts: i32| {
        let rp = RouteParams {
            max_trip_duration: 240,
            max_lts,
            ..RouteParams::default()
        };
        let t = travel_time_seconds(net, &[o], &[d], Mode::Bicycle, &rp, |_, t| t.map(|t| t[0]));
        i64::from(t.unwrap()[0].unwrap())
    };
    // 111 m apart: walked along, in the matrix's seconds
    let walked = direct(&net, west, east, &p);
    let on_foot = direct(&net, west, east, &params(Mode::Walk));
    assert_eq!(walked.total_duration_s, on_foot.total_duration_s);
    assert_eq!(
        i64::from(walked.total_duration_s),
        seconds(&net, west, east, 2)
    );
    assert_eq!(walked.legs[0].mode, "BICYCLE");
    assert_eq!(walked.legs[0].geometry, on_foot.legs[0].geometry);
    // 1.1 km apart, 555 m from the ends: walking along (1.1 km) beats
    // walking 1.1 km to the ends and riding round the block
    let (sw, se) = (
        split(&net, WEST, Mode::Bicycle),
        split(&net, EAST, Mode::Bicycle),
    );
    let ends = by_the_ends(&net, &sw, &se, Mode::Bicycle, p.req()).unwrap();
    let walk_along = r.along_segment(&sw, &se).unwrap().dur + se.distance_to_edge_mm / 1000;
    assert!(walk_along < ends);
    for (o, d) in [(WEST, EAST), (EAST, WEST)] {
        let it = direct(&net, o, d, &p);
        assert_eq!(it.total_duration_s, walk_along);
        assert_eq!(i64::from(it.total_duration_s), seconds(&net, o, d, 2));
    }
    // 1.9 km apart, 166 m from the ends: walking to the ends and riding
    // round the block beats walking along
    let (fw, fe) = ((-0.0001, 0.0015), (-0.0001, 0.0185));
    let (sw, se) = (
        split(&net, fw, Mode::Bicycle),
        split(&net, fe, Mode::Bicycle),
    );
    let ends = by_the_ends(&net, &sw, &se, Mode::Bicycle, p.req()).unwrap();
    let walk_along = r.along_segment(&sw, &se).unwrap().dur + se.distance_to_edge_mm / 1000;
    assert!(ends + 300 < walk_along);
    let it = direct(&net, fw, fe, &p);
    assert_eq!(it.total_duration_s, ends);
    let m = seconds(&net, fw, fe, 2);
    assert!(
        (0..=1).contains(&(i64::from(ends) - m)),
        "{ends} against the matrix's {m}"
    );
    // the same street ridden with a highest stress of 3: the matrix's time
    let mut p3 = params(Mode::Bicycle);
    p3.max_lts = 3;
    for (o, d) in [(west, east), (WEST, EAST), (EAST, WEST)] {
        let ridden = direct(&net, o, d, &p3);
        assert_eq!(i64::from(ridden.total_duration_s), seconds(&net, o, d, 3));
        assert!(i64::from(ridden.total_duration_s) + 60 < seconds(&net, o, d, 2));
    }
    // stress 3 and no walking: ridden along the segment, both ways, as the
    // matrix rides it
    let net = long_street(&[("highway", "residential"), ("lts", "3"), ("foot", "no")]);
    let (so, sd) = (
        split(&net, west, Mode::Bicycle),
        split(&net, east, Mode::Bicycle),
    );
    assert_eq!(so.edge, sd.edge);
    assert!(net.edge_flags[so.edge as usize] & ALLOWS_PEDESTRIAN == 0);
    let r = Router::new(&net, Mode::Bicycle, p.req(), false);
    for (a, b, o, d) in [(so, sd, west, east), (sd, so, east, west)] {
        assert_eq!(r.along_segment(&a, &b).map(|a| a.mode), Some(Mode::Bicycle));
        let it = direct(&net, o, d, &p);
        assert_eq!(i64::from(it.total_duration_s), seconds(&net, o, d, 2));
        assert_eq!(i64::from(it.total_duration_s), seconds(&net, o, d, 4));
    }
}

/// The same point as origin and destination: a trip of no length along
/// the street, the walks off the street there and back (R5's search goes
/// to a corner and back).
#[test]
fn the_same_point_is_a_trip_of_no_length_along_the_street() {
    let net = long_street(&[("highway", "residential")]);
    for mode in [Mode::Walk, Mode::Bicycle, Mode::Car] {
        let s = split(&net, WEST, mode);
        let it = direct(&net, WEST, WEST, &params(mode));
        let off = s.distance_to_edge_mm / 1000; // 1 m/s
        assert_eq!(it.total_duration_s, 2 * off, "{mode:?}");
        assert_eq!(
            i64::from(it.total_duration_s),
            street_seconds(&net, WEST, WEST, mode).unwrap()
        );
        assert_eq!(it.legs[0].geometry, vec![point(&s), point(&s)]);
        assert_eq!(it.total_distance, 22, "{mode:?}");
    }
}

/// On the Porto Alegre sample: pairs of a point of a grid and a point 10
/// to 250 m from it, by each mode. Where both meet the same segment, the
/// itinerary is never slower than the search's route through an end of
/// the segment, and it is the faster of the trip along the segment and
/// that route. It is never slower than the matrix where it goes along the
/// segment at the matrix's speed (on foot; by car where the segment has
/// the same speed both ways; by a bicycle that may ride it), and takes the
/// matrix's seconds but where another street joins the two ends of the
/// segment by a shorter way (the matrix on foot and by car then keeps the
/// time along the segment, which it does not compare with any route). By
/// bicycle the matrix takes the faster of the two as well, so the itinerary
/// takes its seconds, to the second the two round the partial edge at the
/// destination by. Its line runs from where the origin meets the street to
/// where the destination does.
#[test]
fn porto_alegre_pairs_on_one_segment_take_the_matrix_time() {
    let Some(dir) = crate::sample_data::poa() else {
        return;
    };
    let net = crate::street::build::build_network(
        format!("{dir}/poa_osm.pbf"),
        &crate::street::BuildOptions::default(),
    )
    .unwrap();
    let mut rng = 0x2545_f491_4f6c_dd1du64;
    let mut next = || {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        (rng >> 11) as f64 / (1u64 << 53) as f64
    };
    let mut pairs: Vec<(Pt, Pt)> = Vec::new();
    for i in 0..40 {
        for j in 0..40 {
            let lat = -30.11 + 0.09 * (f64::from(i) + 0.5) / 40.0;
            let lon = -51.24 + 0.11 * (f64::from(j) + 0.5) / 40.0;
            let (m, b) = (10.0 + 240.0 * next(), std::f64::consts::TAU * next());
            let dlat = m * b.cos() / 111_111.0;
            let dlon = m * b.sin() / (111_111.0 * lat.to_radians().cos());
            pairs.push(((lat, lon), (lat + dlat, lon + dlon)));
        }
    }
    for mode in [Mode::Walk, Mode::Bicycle, Mode::Car] {
        let p = params(mode);
        let mut scratch = Vec::new();
        let mut same: Vec<(Pt, Pt, Split, Split)> = Vec::new();
        for &(o, d) in &pairs {
            let so = find_split(&net, o.0, o.1, mode, &mut scratch);
            let sd = find_split(&net, d.0, d.1, mode, &mut scratch);
            if let (Some(so), Some(sd)) = (so, sd) {
                if so.edge == sd.edge {
                    same.push((o, d, so, sd));
                }
            }
        }
        assert!(same.len() >= 150, "{mode:?}: {} pairs", same.len());
        let o: Vec<Pt> = same.iter().map(|x| x.0).collect();
        let d: Vec<Pt> = same.iter().map(|x| x.1).collect();
        let (its, _) = detailed_itineraries_noted(&net, None, &o, &d, &p).unwrap();
        let rp = RouteParams {
            max_trip_duration: 240,
            ..RouteParams::default()
        };
        let (mut exact, mut faster, mut walked, mut below) = (0, 0, 0, 0);
        for (k, it) in its.iter().enumerate() {
            let (_, _, so, sd) = same[k];
            let it = it.first().unwrap_or_else(|| panic!("{mode:?} pair {k}"));
            let secs = travel_time_seconds(&net, &o[k..=k], &d[k..=k], mode, &rp, |_, t| {
                t.map(|t| t[0])
            })
            .unwrap()[0]
                .unwrap();
            let t = it.total_duration_s;
            let ends = by_the_ends(&net, &so, &sd, mode, p.req());
            let r = Router::new(&net, mode, p.req(), false);
            let along = r.along_segment(&so, &sd);
            let along_s = along.map(|a| a.dur + sd.distance_to_edge_mm / 1000);
            // the faster of the two (a bicycle that rides along the
            // segment goes straight along it)
            let best = match (along_s, ends) {
                (Some(a), _) if along.is_some_and(|a| a.mode == Mode::Bicycle) => a,
                (Some(a), Some(e)) => a.min(e),
                (a, e) => a.or(e).expect("reached"),
            };
            assert_eq!(t, best, "{mode:?} pair {k}");
            faster += i32::from(ends.is_some_and(|e| t < e));
            // never slower than the matrix where the mode goes along the
            // segment at the matrix's speed: on foot, by car where the
            // segment has the same speed both ways, by a bicycle ridden
            let same_speed = match mode {
                Mode::Walk => true,
                Mode::Car => {
                    net.edge_speed_cms[so.edge as usize] == net.edge_speed_cms[so.edge as usize + 1]
                }
                Mode::Bicycle => along.is_some_and(|a| a.mode == Mode::Bicycle),
            };
            if same_speed {
                assert!(t <= secs, "{mode:?} pair {k}: {t} against {secs}");
            }
            if mode == Mode::Bicycle {
                assert!(
                    (0..=1).contains(&(t - secs)),
                    "{mode:?} pair {k}: {t} against {secs}"
                );
            }
            // straight along the segment where faster than the search
            if t < ends.unwrap_or(i32::MAX) {
                let g = &it.legs[0].geometry;
                let close = |a: [f64; 2], b: [f64; 2]| {
                    (a[0] - b[0]).abs() < 1e-7 && (a[1] - b[1]).abs() < 1e-7
                };
                assert!(close(g[0], point(&so)), "{mode:?} pair {k}");
                assert!(close(g[g.len() - 1], point(&sd)), "{mode:?} pair {k}");
            }
            exact += i32::from(t == secs);
            below += i32::from(t < secs);
            walked += i32::from(t > secs);
        }
        eprintln!(
            "{mode:?}: {} pairs on one segment; {exact} in the matrix's seconds, {below} faster \
             (another street joins the segment's two ends by a shorter way), {walked} slower; \
             {faster} faster than through an end of the \
             segment",
            same.len()
        );
        assert!(faster * 2 >= same.len() as i32, "{mode:?}: {faster}");
    }
}
