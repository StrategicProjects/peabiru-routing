//! Car searches toward a destination return the fastest route: on small
//! networks made by hand where the straight way is slower than a detour,
//! with a turn restriction, after a street scenario that makes an edge
//! faster than any before, and on the Porto Alegre sample against a plain
//! search of the same edges and costs and against the travel-time matrix.

use super::{Req, Router};
use crate::itinerary::{detailed_itineraries_noted, ItineraryParams};
use crate::osm::pbf::{Extract, Member, MemberKind, Relation, Tags, Way};
use crate::street::build::{network_from_extract, network_from_extract_with};
use crate::street::link::{find_split, Split};
use crate::street::{CarSpeeds, Mode, Scenario, StreetNetwork};

/// `(lat, lon)` degrees.
type Pt = (f64, f64);

/// Node positions, `(lat, lon)` in 1e-7 degrees.
type Points = Vec<(i32, i32)>;

/// A tag, owned.
type OwnedTag = (String, String);

/// A way made by hand: id, tags, nodes.
type WaySpec<'a> = (i64, &'a [(&'a str, &'a str)], Points);

/// How a test routes a car search.
#[derive(Clone, Copy, PartialEq, Debug)]
enum How {
    /// As `detailed_itineraries()` does.
    Estimate,
    /// No estimate at all: a plain search of the same edges and costs.
    Plain,
    /// R5's estimate (2.22 m/s), stopping rule and dominance.
    R5,
}

/// The seconds of the car search from `o` to `d` up to the destination's
/// split (no walk off the street there) and the OSM ways of its path up to
/// the destination's edge (which the itinerary's `osm_ids` leave out too).
fn car_search(net: &StreetNetwork, o: &Split, d: &Split, how: How) -> Option<(i32, Vec<i64>)> {
    let mut r = Router::new(net, Mode::Car, Req::new(3.6, 12.0, 2), false);
    r.time_limit = 4 * 3600;
    r.no_estimate = how == How::Plain;
    r.r5_estimate = how == How::R5;
    r.set_origin_split(*o);
    r.set_destination(*d);
    r.route();
    let last = r.final_state(d)?;
    let mut ways: Vec<i64> = Vec::new();
    let path = r.path(last);
    for &id in &path[..path.len() - 1] {
        let e = r.states[id as usize].back_edge;
        if e >= 0 {
            let w = net.pair_way[e as usize / 2];
            if ways.last() != Some(&w) {
                ways.push(w);
            }
        }
    }
    Some((r.states[last as usize].dur, ways))
}

fn split(net: &StreetNetwork, p: Pt) -> Split {
    find_split(net, p.0, p.1, Mode::Car, &mut Vec::new()).expect("linked")
}

fn car_params() -> ItineraryParams {
    ItineraryParams {
        mode: Mode::Car,
        max_car_time: 240,
        max_trip_duration: 240,
        n_threads: 1,
        osm_link_ids: true,
        ..ItineraryParams::default()
    }
}

/// The direct car itinerary from `o` to `d`: seconds and OSM ways.
fn itinerary(net: &StreetNetwork, o: Pt, d: Pt, p: &ItineraryParams) -> Option<(i32, Vec<i64>)> {
    let (mut its, _) = detailed_itineraries_noted(net, None, &[o], &[d], p).unwrap();
    let it = its.pop().unwrap().into_iter().next()?;
    let mut ways = it.legs[0].osm_ids.clone();
    ways.dedup();
    Some((it.total_duration_s, ways))
}

fn tags(kv: &[(&str, &str)]) -> Tags {
    Tags(
        kv.iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
    )
}

/// A street made by hand: ways of nodes at `(lat, lon)` in 1e-7 degrees.
fn extract(ways: Vec<WaySpec>, relations: Vec<Relation>) -> Extract {
    // nodes by position, numbered in order of first appearance
    let mut pos: Vec<(i32, i32)> = Vec::new();
    let mut out = Vec::new();
    let mut refs: Vec<u32> = Vec::new();
    for (id, kv, pts) in ways {
        let mut nodes = Vec::new();
        for p in pts {
            let i = match pos.iter().position(|&q| q == p) {
                Some(i) => i,
                None => {
                    pos.push(p);
                    refs.push(0);
                    pos.len() - 1
                }
            };
            refs[i] += 1;
            nodes.push(1 + i as i64);
        }
        out.push(Way {
            id,
            tags: tags(kv),
            nodes,
        });
    }
    // every node is a vertex (a network needs 40 of them in a piece, or
    // the piece is dropped as an island)
    for r in &mut refs {
        *r = (*r).max(2);
    }
    let node_ids: Vec<i64> = (1..=pos.len() as i64).collect();
    let mut member_ways_present: Vec<i64> = out.iter().map(|w| w.id).collect();
    member_ways_present.sort_unstable();
    Extract {
        ref_counts: refs,
        member_nodes_present: node_ids.clone(),
        member_ways_present,
        lat: pos.iter().map(|p| p.0).collect(),
        lon: pos.iter().map(|p| p.1).collect(),
        node_ids,
        ways: out,
        relations,
        node_tags: Vec::new(),
        pois: Vec::new(),
    }
}

const SLOW: &[(&str, &str)] = &[("highway", "residential"), ("maxspeed", "10")];
const FAST: &[(&str, &str)] = &[("highway", "primary"), ("maxspeed", "100")];

/// Ways in 1e-7 degrees near the equator (1e-3 degrees is about 111 m): a
/// slow straight street (way 1, 10 km/h) from west to east, 2.4 km, a fast
/// street (100 km/h) going on 1.1 km past its east end (way 4), and a fast
/// detour that
/// leaves it at the west end northwards (way 2), runs east 1.1 km north of
/// it (way 3) and comes back down at the east end (way 5).
fn detour() -> Extract {
    let p = |lat: f64, lon: f64| ((lat * 1e4) as i32, (lon * 1e4) as i32);
    // nodes every 1e-3 degrees (a unit of `p`, about 111 m) or less
    let seg = |a: (f64, f64), b: (f64, f64)| {
        let n = ((b.0 - a.0).abs().max((b.1 - a.1).abs()) / 1.0).ceil() as usize;
        (0..=n)
            .map(|i| {
                let f = i as f64 / n as f64;
                p(a.0 + (b.0 - a.0) * f, a.1 + (b.1 - a.1) * f)
            })
            .collect::<Vec<_>>()
    };
    let line = |lat: f64, lon0: f64, lon1: f64| seg((lat, lon0), (lat, lon1));
    extract(
        vec![
            (1, SLOW, line(0.0, 0.0, 22.0)),
            (4, FAST, line(0.0, 22.0, 32.0)),
            (2, FAST, seg((0.0, 0.0), (10.0, 0.0))),
            (3, FAST, line(10.0, 0.0, 22.0)),
            (5, FAST, seg((10.0, 22.0), (0.0, 22.0))),
        ],
        Vec::new(),
    )
}

/// The detour's points: on the slow street near its west and east ends.
fn detour_points() -> (Pt, Pt) {
    ((0.0, 0.0005), (0.0, 0.0215))
}

/// The straight way is greedy (its every step brings the car nearer) and
/// slower; the detour is the fastest route. The itinerary takes it, as the
/// plain search does; R5's estimate (2.22 m/s for every edge) overstates
/// the time left about tenfold on the fast streets and takes the straight
/// way.
#[test]
fn the_car_takes_the_fastest_route_not_the_greedy_one() {
    let net = network_from_extract(detour());
    let (o, d) = detour_points();
    let (so, sd) = (split(&net, o), split(&net, d));
    let (est, ways) = car_search(&net, &so, &sd, How::Estimate).unwrap();
    let (plain, plain_ways) = car_search(&net, &so, &sd, How::Plain).unwrap();
    let (r5, r5_ways) = car_search(&net, &so, &sd, How::R5).unwrap();
    assert_eq!(est, plain);
    assert_eq!(ways, plain_ways);
    assert_eq!(ways, vec![1, 2, 3, 5], "{ways:?}");
    assert_eq!(r5_ways, vec![1], "{r5_ways:?}");
    assert!(r5 > 2 * est, "{r5} {est}");
    // the itinerary: the search's seconds and the walk off the street
    let (secs, it_ways) = itinerary(&net, o, d, &car_params()).unwrap();
    let off = crate::itinerary::geom::off_street_s(&sd, Req::new(3.6, 12.0, 2).walk);
    assert_eq!(secs, est + off);
    assert_eq!(it_ways, ways);
}

/// The detour as a drive with something to say: from Rua Velha by a ramp
/// signed to the exit, round a roundabout and along a numbered road. The
/// edges of the itinerary, asked for by their ids, give the streets in the
/// order they are driven.
#[test]
fn the_streets_of_a_car_itinerary_are_named_in_order() {
    let p = |lat: i32, lon: i32| (lat * 10_000, lon * 10_000);
    let line = |lat: i32, lon0: i32, lon1: i32| (lon0..=lon1).map(|c| p(lat, c)).collect();
    let up = |lon: i32, lat0: i32, lat1: i32| -> Points {
        if lat0 < lat1 {
            (lat0..=lat1).map(|r| p(r, lon)).collect()
        } else {
            (lat1..=lat0).rev().map(|r| p(r, lon)).collect()
        }
    };
    let ways: Vec<WaySpec> = vec![
        (
            1,
            &[
                ("highway", "residential"),
                ("maxspeed", "10"),
                ("name", "Rua Velha"),
            ],
            line(0, 0, 22),
        ),
        // one way north, drawn southwards
        (
            2,
            &[
                ("highway", "motorway_link"),
                ("maxspeed", "80"),
                ("oneway", "-1"),
                ("junction:ref", "12"),
                ("destination", "Olinda"),
                ("destination:ref", "BR-101"),
            ],
            up(0, 9, 0),
        ),
        // clockwise round (10, 0): in at the south, out at the east, three
        // of its four edges later
        (
            3,
            &[
                ("highway", "primary"),
                ("maxspeed", "80"),
                ("junction", "roundabout"),
                ("name", "Praça Nova"),
            ],
            vec![p(9, 0), p(10, -1), p(11, 0), p(10, 1), p(9, 0)],
        ),
        (
            4,
            &[
                ("highway", "trunk"),
                ("maxspeed", "100"),
                ("ref", "BR-101"),
                ("name", "Rodovia"),
                ("destination:forward", "Olinda"),
                ("destination:backward", "Recife"),
            ],
            line(10, 1, 22),
        ),
        (
            5,
            &[("highway", "secondary"), ("maxspeed", "80")],
            up(22, 10, 0),
        ),
    ];
    let build = |names: bool| {
        let street = network_from_extract_with(extract(ways.clone(), Vec::new()), names);
        crate::Network::new(street, crate::TransitLayer::default())
    };
    let net = build(true);
    let (o, d) = detour_points();
    let trip =
        |net: &crate::Network| crate::detailed_itineraries(net, &[o], &[d], &car_params()).unwrap();
    let trips = trip(&net);
    let edges = &trips[0][0].legs[0].edge_ids;
    let t = crate::street_edge_attributes(&net, edges).unwrap();
    assert_eq!(&t.edge_id, edges);

    // one line per run of edges of the same way
    let opt = |x: &Option<String>| x.clone().unwrap_or("-".into());
    let mut said: Vec<String> = (0..edges.len())
        .map(|i| {
            format!(
                "{} {} {} {} {} {} {} {} roundabout={} ramp={}",
                t.osm_id[i],
                opt(&t.name[i]),
                opt(&t.r#ref[i]),
                opt(&t.destination[i]),
                opt(&t.destination_ref[i]),
                opt(&t.junction_ref[i]),
                opt(&t.highway[i]),
                t.class[i],
                t.roundabout[i],
                t.ramp[i]
            )
        })
        .collect();
    said.dedup();
    assert_eq!(
        said,
        [
            "1 Rua Velha - - - - residential OTHER roundabout=false ramp=false",
            "2 - - Olinda BR-101 12 motorway_link OTHER roundabout=false ramp=true",
            "3 Praça Nova - - - - primary PRIMARY roundabout=true ramp=false",
            "4 Rodovia BR-101 Olinda - - trunk OTHER roundabout=false ramp=false",
            "5 - - - - - secondary SECONDARY roundabout=false ramp=false",
            // the destination's edge
            "1 Rua Velha - - - - residential OTHER roundabout=false ramp=false",
        ]
    );
    // the ramp and the road are driven edge by edge, all of a way's named;
    // the itinerary has the first edge of the roundabout alone
    let of_way = |w: i64| t.osm_id.iter().filter(|&&x| x == w).count();
    assert_eq!((of_way(2), of_way(3), of_way(4)), (9, 1, 21));
    let road: f64 = (0..edges.len())
        .filter(|&i| t.osm_id[i] == 4)
        .map(|i| t.length_m[i])
        .sum();
    assert!((road - 21.0 * 111.2).abs() < 21.0, "{road}");

    // without names: the same trip, and only what the network always has
    let plain = build(false);
    assert_eq!(trip(&plain), trips);
    let u = crate::street_edge_attributes(&plain, edges).unwrap();
    assert!(!plain.has_street_names());
    assert_eq!((&u.osm_id, &u.class), (&t.osm_id, &t.class));
    assert_eq!((&u.roundabout, &u.length_m), (&t.roundabout, &t.length_m));
    let none = vec![None; edges.len()];
    for texts in [
        &u.name,
        &u.r#ref,
        &u.destination,
        &u.destination_ref,
        &u.junction_ref,
        &u.highway,
    ] {
        assert_eq!(texts, &none);
    }
    assert!(u.ramp.iter().all(|&r| !r));
}

/// A turn restriction on the detour (no right turn from the fast northern
/// street down to the slow one at the east end): the fastest route that
/// keeps it goes on east past the end and comes back, and every search
/// agrees on it.
#[test]
fn the_fastest_route_keeps_the_turn_restrictions() {
    let net = detour_restricted();
    assert_eq!(net.n_restrictions(), 1);
    let (o, d) = detour_points();
    let (so, sd) = (split(&net, o), split(&net, d));
    let (est, ways) = car_search(&net, &so, &sd, How::Estimate).unwrap();
    let (plain, plain_ways) = car_search(&net, &so, &sd, How::Plain).unwrap();
    assert_eq!(est, plain);
    assert_eq!(ways, plain_ways);
    assert_eq!(ways, vec![1, 2, 3, 6, 7, 4], "{ways:?}");
    let (secs, it_ways) = itinerary(&net, o, d, &car_params()).unwrap();
    assert_eq!(it_ways, ways);
    assert!(secs >= est);
}

/// The detour with a way on from its north-east corner to the east and
/// down to the far end of the fast street (ways 6 and 7), and no right
/// turn from the northern street (way 3) down way 5.
fn detour_restricted() -> StreetNetwork {
    // a way on from the corner to the east and down to the slow street's
    // far end, so there is a way round
    let p = |lat: i32, lon: i32| (lat * 10_000, lon * 10_000);
    let more = extract(
        vec![
            (6, FAST, vec![p(10, 22), p(10, 32)]),
            (7, FAST, vec![p(10, 32), p(0, 32)]),
        ],
        Vec::new(),
    );
    let mut ex = merge(detour(), more);
    // the node where ways 3 and 5 meet, at (10, 22) * 1e4 / 1e7 degrees
    let corner = 1 + ex
        .lat
        .iter()
        .zip(&ex.lon)
        .position(|(&la, &lo)| (la, lo) == (100_000, 220_000))
        .unwrap() as i64;
    ex.relations.push(Relation {
        id: 9,
        tags: tags(&[("type", "restriction"), ("restriction", "no_right_turn")]),
        members: vec![
            Member {
                kind: MemberKind::Way,
                id: 3,
                role: "from".into(),
            },
            Member {
                kind: MemberKind::Node,
                id: corner,
                role: "via".into(),
            },
            Member {
                kind: MemberKind::Way,
                id: 5,
                role: "to".into(),
            },
        ],
    });
    ex.member_ways_present = {
        let mut w: Vec<i64> = ex.ways.iter().map(|w| w.id).collect();
        w.sort_unstable();
        w
    };
    network_from_extract(ex)
}

/// On the detour, with and without its turn restriction, between points on
/// every street both ways: the travel-time matrix by car counts the turn
/// onto the destination's street segment (and keeps the turn restriction
/// there), so its seconds are those of the car search to the split point
/// (with the walk off the street) but for a second of rounding on the
/// partial edge; R5's rule, without that turn, is faster where the last
/// turn costs something.
#[test]
fn car_matrices_count_the_turn_onto_the_destination_edge() {
    use crate::street::router::{car_breakdown, route, ModeGraph, Search};
    let pts: Vec<Pt> = vec![
        (0.0, 0.0005),
        (0.0, 0.0215),
        (0.0, 0.0105),
        (0.0, 0.0275),
        (0.0005, 0.0),
        (0.001, 0.0105),
        (0.00995, 0.0105),
        (0.0055, 0.0220),
        (0.0055, 0.0219),
        (0.0045, 0.0320),
        (0.0100, 0.0270),
    ];
    for net in [network_from_extract(detour()), detour_restricted()] {
        let g = ModeGraph::with_speeds(&net, Mode::Car, 3.6, 12.0, 2);
        let walk = Req::new(3.6, 12.0, 2).walk;
        let mut search = Search::new(&net);
        let (mut turned, mut n) = (0, 0);
        for &o in &pts {
            let so = split(&net, o);
            route(&net, &g, &so, 4 * 3600, &mut search);
            for &d in &pts {
                let sd = split(&net, d);
                if sd.edge == so.edge {
                    continue;
                }
                let [r5, _, matrix] = car_breakdown(&net, &g, &sd, &search);
                let secs = crate::street::router::travel_time_seconds(
                    &net,
                    &[o],
                    &[d],
                    Mode::Car,
                    &crate::street::RouteParams {
                        max_trip_duration: 240,
                        ..Default::default()
                    },
                    |_, t| t.map(|t| t[0]),
                )
                .unwrap()[0]
                    .unwrap();
                assert_eq!(i64::from(secs), matrix, "{o:?} {d:?}");
                let (plain, _) = car_search(&net, &so, &sd, How::Plain).unwrap();
                let off = crate::itinerary::geom::off_street_s(&sd, walk);
                let diff = i64::from(plain + off) - matrix;
                assert!(
                    (0..=1).contains(&diff),
                    "{o:?} {d:?}: {} {matrix}",
                    plain + off
                );
                assert!(matrix >= r5, "{o:?} {d:?}");
                n += 1;
                turned += usize::from(matrix > r5 + 1);
            }
        }
        assert!(n > 80 && turned > 10, "{n} {turned}");
    }
}

/// Two extracts in one (the nodes of `b` at the positions of `a`'s are
/// the same nodes).
fn merge(a: Extract, b: Extract) -> Extract {
    let mut ways: Vec<(i64, Vec<OwnedTag>, Points)> = Vec::new();
    for ex in [&a, &b] {
        for w in &ex.ways {
            let pts = w
                .nodes
                .iter()
                .map(|&n| (ex.lat[n as usize - 1], ex.lon[n as usize - 1]))
                .collect();
            ways.push((w.id, w.tags.0.clone(), pts));
        }
    }
    let kv: Vec<Vec<(&str, &str)>> = ways
        .iter()
        .map(|w| w.1.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect())
        .collect();
    let mut ex = extract(
        ways.iter()
            .zip(&kv)
            .map(|(w, kv)| (w.0, kv.as_slice(), w.2.clone()))
            .collect(),
        Vec::new(),
    );
    ex.relations = a.relations;
    ex
}

/// A street scenario that makes the slow street faster than any street
/// was (200 km/h): the scenario network has its own fastest edge, and the
/// itinerary goes straight, as the plain search on that network does.
#[test]
fn a_scenario_faster_than_any_street_keeps_the_route_fastest() {
    let net = network_from_extract(detour());
    let (o, d) = detour_points();
    let mut p = car_params();
    let before = itinerary(&net, o, d, &p).unwrap();
    assert_eq!(before.1, vec![1, 2, 3, 5]);
    p.scenario = Scenario {
        car_speeds: CarSpeeds::KmhByWay(vec![(1, 200.0)]),
        ..Scenario::default()
    };
    let after = itinerary(&net, o, d, &p).unwrap();
    assert_eq!(after.1, vec![1], "{after:?}");
    let scen = p.scenario.apply(&net).unwrap().unwrap();
    assert!(scen.car_bound().speed_mm_s > net.car_bound().speed_mm_s);
    let (so, sd) = (split(&scen, o), split(&scen, d));
    let (plain, _) = car_search(&scen, &so, &sd, How::Plain).unwrap();
    let (est, _) = car_search(&scen, &so, &sd, How::Estimate).unwrap();
    assert_eq!(est, plain);
    let off = crate::itinerary::geom::off_street_s(&sd, Req::new(3.6, 12.0, 2).walk);
    assert_eq!(after.0, plain + off);
    // the base network's bound was computed before and is not the
    // scenario's
    assert!(after.0 < before.0);
}

/// Points spread over the middle of the Porto Alegre sample.
fn poa_points(n: usize, seed: u64) -> Vec<Pt> {
    let mut rng = crate::street::link::tests::Rng(seed);
    (0..n)
        .map(|_| (-30.11 + 0.11 * rng.unit(), -51.24 + 0.11 * rng.unit()))
        .collect()
}

/// On the Porto Alegre sample, every pair of 40 points both ways: the car
/// itinerary takes exactly the time of a plain search of the same edges
/// and costs (with the walk off the street at the destination; between two
/// points on one street segment, the faster of that and the trip straight
/// along the segment, which is the matrix's where the segment has the same
/// speed both ways); it takes
/// the travel-time matrix's seconds (which count the turn onto the
/// destination's edge too) but for a second of rounding on the partial
/// edge at the destination (the matrix keeps the fastest state inside
/// turn restrictions too, so this holds on a network with them);
/// every pair the matrix reaches within the limit has an
/// itinerary; one thread gives what many do; and a saved network gives
/// what the built one does.
#[test]
fn car_itineraries_take_the_fastest_time_on_the_sample() {
    let Some(dir) = crate::sample_data::poa() else {
        return;
    };
    let network = crate::build_from_dir(&dir, &Default::default()).unwrap();
    let net = network.street();
    let pts = poa_points(40, 2019);
    let (mut o, mut d) = (Vec::new(), Vec::new());
    for (i, &a) in pts.iter().enumerate() {
        for (j, &b) in pts.iter().enumerate() {
            if i != j {
                o.push(a);
                d.push(b);
            }
        }
    }
    let mut p = car_params();
    p.max_car_time = 60;
    p.max_trip_duration = 60;
    p.osm_link_ids = false;
    p.n_threads = 0;
    let (its, _) = detailed_itineraries_noted(net, None, &o, &d, &p).unwrap();
    p.n_threads = 1;
    let (one, _) = detailed_itineraries_noted(net, None, &o, &d, &p).unwrap();
    assert_eq!(its, one, "1 thread against many");
    // the saved network
    let file = std::env::temp_dir().join(format!("peabiru-car-{}.network", std::process::id()));
    network.save(&file).unwrap();
    let loaded = crate::Network::load(&file).unwrap();
    std::fs::remove_file(&file).unwrap();
    let (saved, _) = detailed_itineraries_noted(loaded.street(), None, &o, &d, &p).unwrap();
    assert_eq!(its, saved, "saved against built");

    let rp = crate::street::RouteParams {
        max_trip_duration: 60,
        n_threads: 0,
        ..Default::default()
    };
    let walk = Req::new(3.6, 12.0, 2).walk;
    let (mut n, mut slower, mut faster, mut plain_eq, mut max_up, mut max_down) =
        (0, 0, 0, 0, 0, 0);
    let mut same_edge = 0;
    let mut scratch = Vec::new();
    for k in 0..o.len() {
        let secs = crate::street::router::travel_time_seconds(
            net,
            &o[k..=k],
            &d[k..=k],
            Mode::Car,
            &rp,
            |_, t| t.map(|t| t[0]),
        )
        .unwrap()[0]
            .filter(|&s| s != i32::MAX);
        let it = its[k].first();
        let (Some(so), Some(sd)) = (
            find_split(net, o[k].0, o[k].1, Mode::Car, &mut scratch),
            find_split(net, d[k].0, d[k].1, Mode::Car, &mut scratch),
        ) else {
            assert!(it.is_none());
            continue;
        };
        let Some(secs) = secs else {
            assert!(it.is_none(), "pair {k}: an itinerary but no matrix time");
            continue;
        };
        if secs > 60 * 60 {
            continue;
        }
        let it = it.unwrap_or_else(|| panic!("pair {k}: no itinerary, the matrix {secs} s"));
        n += 1;
        // the plain search, exactly; a pair on one street segment takes
        // the trip straight along the segment where that is faster, which
        // is the matrix's (here, often only the walks off the street) where
        // the segment has the same speed both ways
        let off = crate::itinerary::geom::off_street_s(&sd, walk);
        let (plain, _) = car_search(net, &so, &sd, How::Plain).unwrap();
        if so.edge == sd.edge {
            let r = Router::new(net, Mode::Car, Req::new(3.6, 12.0, 2), false);
            let along = r.along_segment(&so, &sd).expect("both ways").dur + off;
            assert_eq!(it.total_duration_s, along.min(plain + off), "pair {k}");
            let e = so.edge as usize;
            if net.edge_speed_cms[e] == net.edge_speed_cms[e + 1] {
                assert!(it.total_duration_s <= secs, "pair {k}");
                assert!(along == secs, "pair {k}");
            }
            same_edge += 1;
            continue;
        }
        assert_eq!(it.total_duration_s, plain + off, "pair {k}");
        plain_eq += 1;
        let diff = it.total_duration_s - secs;
        if diff > 0 {
            slower += 1;
            max_up = max_up.max(diff);
        } else if diff < 0 {
            faster += 1;
            max_down = max_down.max(-diff);
        }
        // the partial edge rounded to the nearest second, where the
        // matrix rounds down
        assert!(
            (0..=1).contains(&diff),
            "pair {k}: {} against {secs}",
            it.total_duration_s
        );
        // and in minutes: the matrix's minute or the next
        assert!(it.total_duration_s / 60 <= secs / 60 + 1, "pair {k}");
    }
    eprintln!(
        "poa car: {n} pairs, {plain_eq} = plain search; against the matrix {slower} slower (max \
         {max_up} s), {faster} faster (max {max_down} s), {same_edge} on one segment (along it where faster)"
    );
    assert!(n > 1000, "{n}");
}

/// The bound of a car search: the fastest car edge, and none on a network
/// without cars.
#[test]
fn the_bound_reads_the_fastest_car_edge() {
    let net = network_from_extract(detour());
    let b = net.car_bound();
    let fastest = net
        .edge_flags
        .iter()
        .zip(&net.edge_speed_cms)
        .filter(|(&f, _)| f & crate::street::flags::ALLOWS_CAR != 0)
        .map(|(_, &s)| s)
        .max()
        .unwrap();
    assert_eq!(
        b.speed_mm_s,
        f64::from(crate::street::labels::cms_to_ms(fastest)) * 1000.0
    );
    let foot = network_from_extract(extract(
        vec![(1, &[("highway", "footway")], vec![(0, 0), (0, 10_000)])],
        Vec::new(),
    ));
    assert_eq!(foot.car_bound().speed_mm_s, 0.0);
    // a copy that changes speeds drops the bound with the other things kept
    let mut copy = net.clone();
    copy.forget_kept();
    assert!(copy.car_bound.get().is_none());
}

/// Measurement (ignored): per car pair of a grid on the Porto Alegre
/// sample (or of the points of `PEABIRU_CARGAP_POINTS`), the matrix's
/// seconds by R5's way of reading a destination (the least vertex time plus
/// the partial edge at the forward speed; the vertex times are this
/// search's, which keeps the fastest state inside turn restrictions), with
/// the turn onto the destination's edge, with each direction's speed too
/// (the matrix), and the itinerary's seconds; CSV to `PEABIRU_CARGAP_OUT`.
#[test]
#[ignore]
fn measure_car_gap() {
    use crate::street::router::{car_breakdown, route, ModeGraph, Search};
    let Some(dir) = crate::sample_data::poa() else {
        return;
    };
    let out = std::env::var("PEABIRU_CARGAP_OUT").expect("PEABIRU_CARGAP_OUT");
    let network = crate::build_from_dir(&dir, &Default::default()).unwrap();
    let net = network.street();
    // PEABIRU_CARGAP_GRID="lat0,lon0,dlat,dlon,ny,nx"
    let grid: Vec<f64> = std::env::var("PEABIRU_CARGAP_GRID")
        .unwrap_or_else(|_| "-30.105,-51.235,0.10,0.10,9,8".into())
        .split(',')
        .map(|x| x.parse().unwrap())
        .collect();
    let (ny, nx) = (grid[4] as i32, grid[5] as i32);
    let mut pts = Vec::new();
    for i in 0..ny {
        for j in 0..nx {
            pts.push((
                grid[0] + grid[2] * f64::from(i) / f64::from(ny - 1),
                grid[1] + grid[3] * f64::from(j) / f64::from(nx - 1),
            ));
        }
    }
    // PEABIRU_CARGAP_POINTS: a CSV id,lon,lat instead of the grid, its
    // first PEABIRU_CARGAP_ORIGINS points as origins
    let mut n_origins = usize::MAX;
    if let Ok(f) = std::env::var("PEABIRU_CARGAP_POINTS") {
        pts = std::fs::read_to_string(f)
            .unwrap()
            .lines()
            .skip(1)
            .map(|l| {
                let c: Vec<&str> = l.split(',').collect();
                (c[2].parse().unwrap(), c[1].parse().unwrap())
            })
            .collect();
        n_origins =
            std::env::var("PEABIRU_CARGAP_ORIGINS").map_or(usize::MAX, |n| n.parse().unwrap());
    }
    eprintln!("restrictions {}", net.n_restrictions());
    let g = ModeGraph::with_speeds(net, Mode::Car, 3.6, 12.0, 2);
    let walk = Req::new(3.6, 12.0, 2).walk;
    let mut scratch = Vec::new();
    let splits: Vec<Option<Split>> = pts
        .iter()
        .map(|&(la, lo)| find_split(net, la, lo, Mode::Car, &mut scratch))
        .collect();
    let mut a = Search::new(net);
    let mut csv = String::from("o,d,same_edge,r5,turn_fwd,own,itin,restricted_net\n");
    let restricted = net.n_restrictions() > 0;
    for (i, so) in splits.iter().enumerate().take(n_origins) {
        let Some(so) = so else { continue };
        route(net, &g, so, 4 * 3600, &mut a);
        for (j, sd) in splits.iter().enumerate() {
            let Some(sd) = sd else { continue };
            if i == j {
                continue;
            }
            let [r5, tf, own] = car_breakdown(net, &g, sd, &a);
            let off = crate::itinerary::geom::off_street_s(sd, walk);
            let it = car_search(net, so, sd, How::Estimate).map_or(-1, |(t, _)| t + off);
            let f = |x: i64| if x == i64::MAX { -1 } else { x };
            csv.push_str(&format!(
                "{i},{j},{},{},{},{},{it},{restricted}\n",
                u8::from(so.edge == sd.edge),
                f(r5),
                f(tf),
                f(own),
            ));
        }
    }
    std::fs::write(out, csv).unwrap();
}

// The car search of the matrices keeps, of the states inside the same turn
// restrictions (the same progress through them) at the end of an edge, the
// earliest; R5 keeps the first to reach the edge, whatever its time.

/// The least time of each car state `(edge, restriction progress)`.
type BruteStates = std::collections::BTreeMap<(u32, Vec<(u32, u32)>), i32>;

/// The best time of every car state `(edge, restriction progress)` from
/// `o`, by relaxing every state until none improves: no queue, no
/// dominance between states, only the least time of each state (the
/// steps and their costs are the search's: the traversal of the next edge,
/// the turn onto it, a second at least, and the limit).
fn brute_car_states(
    net: &StreetNetwork,
    g: &crate::street::router::ModeGraph,
    o: &Split,
    limit: i32,
) -> BruteStates {
    use crate::street::flags::LINK;
    use crate::street::router::{advance_restrictions, car_turn_cost, start_restrictions};
    let mut best = std::collections::BTreeMap::new();
    for (e, t) in crate::street::router::start_states(net, g, o) {
        let mut m = Vec::new();
        start_restrictions(net, &mut m, e as u32);
        let cur = best.entry((e as u32, m)).or_insert(i32::MAX);
        *cur = (*cur).min(t);
    }
    loop {
        let mut changed = false;
        let states: Vec<_> = best.iter().map(|(k, &t)| (k.clone(), t)).collect();
        for ((e, m), t) in states {
            let e = e as usize;
            let e_link = net.edge_flags[e] & LINK != 0;
            let out = net.out_angle(e);
            for a in g.arcs(net, net.edge_to(e)) {
                if a.step < 0 || (a.link && e_link) {
                    continue;
                }
                let mut m1 = if m.is_empty() {
                    Vec::new()
                } else {
                    match advance_restrictions(net, &m, a.edge) {
                        Some(m1) => m1,
                        None => continue,
                    }
                };
                start_restrictions(net, &mut m1, a.edge);
                let mut t1 = t + a.step + car_turn_cost(out, i32::from(a.in_deg));
                if t1 == t {
                    t1 += 1;
                }
                if t1 >= limit {
                    continue;
                }
                let cur = best.entry((a.edge, m1)).or_insert(i32::MAX);
                if t1 < *cur {
                    *cur = t1;
                    changed = true;
                }
            }
        }
        if !changed {
            return best;
        }
    }
}

/// The car's seconds to `d` (off the street included) from the states of
/// [`brute_car_states`]: over every state at the end of an edge into
/// either vertex of `d`'s edge whose restrictions allow the turn, its time,
/// the turn onto the direction of `d`'s edge that leaves that vertex and
/// the partial edge at that direction's speed.
fn brute_car_seconds(
    net: &StreetNetwork,
    g: &crate::street::router::ModeGraph,
    best: &BruteStates,
    d: &Split,
) -> Option<i64> {
    use crate::street::router::{advance_restrictions, car_turn_cost};
    let mut res = i64::MAX;
    for (edge, v, dist) in [
        (d.edge as usize, d.vertex0, d.distance0_mm),
        (d.edge as usize + 1, d.vertex1, d.distance1_mm),
    ] {
        let on = (crate::street::labels::cms_to_ms(net.edge_speed_cms[edge]) * 1000.0f32) as i32;
        if on <= 0 {
            continue;
        }
        for ((e, m), &t) in best {
            let e = *e as usize;
            if net.edge_to(e) != v as usize {
                continue;
            }
            if !m.is_empty() && advance_restrictions(net, m, edge as u32).is_none() {
                continue;
            }
            let turn = car_turn_cost(net.out_angle(e), net.in_angle(edge));
            res = res.min(i64::from(t) + i64::from(turn) + i64::from(dist / on));
        }
    }
    (res != i64::MAX).then(|| res + i64::from(d.distance_to_edge_mm / g.sp.walk_mms))
}

/// The matrix's seconds from `o` to every point of `ds` (`None` for a
/// point on `o`'s street segment, which is timed along it).
fn matrix_car_seconds(
    net: &StreetNetwork,
    g: &crate::street::router::ModeGraph,
    o: &Split,
    ds: &[Split],
    limit: i32,
) -> Vec<Option<Option<i64>>> {
    use crate::street::router::{route, time_to_point, Search};
    let mut s = Search::new(net);
    route(net, g, o, limit, &mut s);
    ds.iter()
        .map(|d| (d.edge != o.edge).then(|| time_to_point(net, g, o, d, &s)))
        .collect()
}

/// Way `id` with `highway=primary` at `kmh`, through `pts`.
fn owned_way(id: i64, kmh: u32, nodes: Vec<i64>) -> Way {
    Way {
        id,
        tags: Tags(vec![
            ("highway".into(), "primary".into()),
            ("maxspeed".into(), kmh.to_string()),
        ]),
        nodes,
    }
}

/// An extract of `ways` over nodes at `pos` (`(lat, lon)` in 1e-7
/// degrees, node `i + 1` at `pos[i]`), every node an intersection.
fn extract_of(pos: &[(i32, i32)], ways: Vec<Way>, relations: Vec<Relation>) -> Extract {
    let node_ids: Vec<i64> = (1..=pos.len() as i64).collect();
    let mut member_ways_present: Vec<i64> = ways.iter().map(|w| w.id).collect();
    member_ways_present.sort_unstable();
    Extract {
        ref_counts: vec![2; pos.len()],
        member_nodes_present: node_ids.clone(),
        member_ways_present,
        lat: pos.iter().map(|p| p.0).collect(),
        lon: pos.iter().map(|p| p.1).collect(),
        node_ids,
        ways,
        relations,
        node_tags: Vec::new(),
        pois: Vec::new(),
    }
}

fn restriction_rel(id: i64, kind: &str, from: i64, via: Member, to: i64) -> Relation {
    let way = |id: i64, role: &str| Member {
        kind: MemberKind::Way,
        id,
        role: role.into(),
    };
    Relation {
        id,
        tags: tags(&[("type", "restriction"), ("restriction", kind)]),
        members: vec![way(from, "from"), via, way(to, "to")],
    }
}

/// Near the equator, 1e-3 degrees (about 111 m) to a unit: a slow street
/// (way 1, 10 km/h) from the junction J at (0, 0) north to P at (0.5, 0);
/// from P a fast loop (way 2, 100 km/h) that bends west and south, three
/// quarters of a circle of radius 0.5 in steps too small to cost a turn, and
/// comes back east into J; from J a fast street east to K at (0, 2) (way
/// 3), and from K fast streets north (way 4) and on east (way 5). No left
/// turn from way 3 onto way 4 at K, so every state at the end of way 3 is
/// inside that restriction. With `with_loop` false, no way 2.
fn first_is_slower(with_loop: bool) -> StreetNetwork {
    let mut pos: Vec<(i32, i32)> = vec![(0, 0), (5_000, 0), (0, 20_000)];
    let (j, p, k) = (1, 2, 3);
    let mut ways = vec![owned_way(1, 10, vec![j, p]), owned_way(3, 100, vec![j, k])];
    if with_loop {
        let mut nodes = vec![p];
        for i in 1..=12 {
            let a = f64::from(i) * 22.5f64.to_radians();
            pos.push((
                (5_000.0 + 5_000.0 * a.sin()).round() as i32,
                (-5_000.0 + 5_000.0 * a.cos()).round() as i32,
            ));
            nodes.push(pos.len() as i64);
        }
        nodes.push(j);
        ways.push(owned_way(2, 100, nodes));
    }
    for (id, dir) in [(4, (1_000, 0)), (5, (0, 1_000))] {
        let mut nodes = vec![k];
        for i in 1..=20 {
            pos.push((dir.0 * i, 20_000 + dir.1 * i));
            nodes.push(pos.len() as i64);
        }
        ways.push(owned_way(id, 100, nodes));
    }
    let via = Member {
        kind: MemberKind::Node,
        id: k,
        role: "via".into(),
    };
    let r = restriction_rel(9, "no_left_turn", 3, via, 4);
    let net = network_from_extract(extract_of(&pos, ways, vec![r]));
    assert_eq!(net.n_restrictions(), 1);
    net
}

/// On [`first_is_slower`], from a point on the slow street 11 m short of
/// P: the car reaches J first by the slow street (16 s), whose state turns
/// left onto way 3 (30 s), and 3 s later by the loop, whose state goes
/// straight on; both are inside the restriction at the end of way 3, the
/// first made is 27 s slower, and the matrix takes the later, faster one
/// to the points past K (and on way 4, by a U-turn on way 5): the
/// itinerary's time but for a second of rounding, the brute force's
/// exactly, 20 s and more faster than without the loop (R5's rule keeps
/// the first state, and gives the time without the loop: 64 s against 37 s
/// to the first point).
#[test]
fn the_matrix_keeps_the_fastest_state_inside_turn_restrictions() {
    use crate::street::router::{route, ModeGraph, Search};
    let net = first_is_slower(true);
    let g = ModeGraph::with_speeds(&net, Mode::Car, 3.6, 12.0, 2);
    let walk = Req::new(3.6, 12.0, 2).walk;
    let o = (0.0004, 0.00001);
    let so = split(&net, o);
    // the slow street reaches J before the loop does
    let mut s = Search::new(&net);
    route(&net, &g, &so, 4 * 3600, &mut s);
    let jv = (0..net.n_vertices())
        .find(|&v| (net.v_lat[v], net.v_lon[v]) == (0, 0))
        .unwrap();
    let into_j = |way: i64| {
        net.in_edges(jv)
            .iter()
            .map(|&e| e as usize)
            .find(|&e| net.pair_way[e / 2] == way)
            .map(|e| s.edge_time[e])
            .unwrap()
    };
    let (slow, by_loop) = (into_j(1), into_j(2));
    assert!(slow < by_loop && by_loop < slow + 30, "{slow} {by_loop}");
    let without = first_is_slower(false);
    let best = brute_car_states(&net, &g, &so, 4 * 3600);
    let mut n = 0;
    for d in [
        (0.0, 0.003),
        (0.00001, 0.00225),
        (0.0, 0.0039),
        (0.001, 0.00201),
    ] {
        let sd = split(&net, d);
        let m = matrix_car_seconds(&net, &g, &so, &[sd], 4 * 3600)[0]
            .unwrap()
            .unwrap();
        assert_eq!(Some(m), brute_car_seconds(&net, &g, &best, &sd), "{d:?}");
        let (plain, _) = car_search(&net, &so, &sd, How::Plain).unwrap();
        let off = crate::itinerary::geom::off_street_s(&sd, walk);
        let diff = i64::from(plain + off) - m;
        assert!((0..=1).contains(&diff), "{d:?}: {} {m}", plain + off);
        let secs = crate::street::router::travel_time_seconds(
            &without,
            &[o],
            &[d],
            Mode::Car,
            &crate::street::RouteParams::default(),
            |_, t| t.map(|t| t[0]),
        )
        .unwrap()[0]
            .unwrap();
        assert!(i64::from(secs) >= m + 20, "{d:?}: {secs} {m}");
        n += 1;
    }
    assert_eq!(n, 4);
}

/// A 7 x 7 grid, 1e-3 degrees between intersections with up to 2e-4 of
/// jitter, every block its own way at 20 to 100 km/h, with random turn
/// restrictions (`no_` and `only_`, by a node and by a way).
pub(crate) fn restricted_grid(seed: u64) -> StreetNetwork {
    const N: i64 = 7;
    let mut rng = crate::street::link::tests::Rng(seed);
    let node = |r: i64, c: i64| 1 + r * N + c;
    let mut pos = Vec::new();
    for r in 0..N {
        for c in 0..N {
            let jit = |rng: &mut crate::street::link::tests::Rng| {
                ((rng.unit() - 0.5) * 4_000.0).round() as i32
            };
            pos.push((
                (r * 10_000) as i32 + jit(&mut rng),
                (c * 10_000) as i32 + jit(&mut rng),
            ));
        }
    }
    // blocks: (way id, end nodes)
    let mut blocks: Vec<(i64, i64, i64)> = Vec::new();
    for r in 0..N {
        for c in 0..N {
            if c + 1 < N {
                blocks.push((100 + blocks.len() as i64, node(r, c), node(r, c + 1)));
            }
            if r + 1 < N {
                blocks.push((100 + blocks.len() as i64, node(r, c), node(r + 1, c)));
            }
        }
    }
    let speeds = [20, 40, 60, 100];
    let ways = blocks
        .iter()
        .map(|&(id, a, b)| owned_way(id, speeds[(rng.next() % 4) as usize], vec![a, b]))
        .collect();
    let at = |v: i64| -> Vec<(i64, i64)> {
        blocks
            .iter()
            .filter_map(|&(id, a, b)| {
                if a == v {
                    Some((id, b))
                } else if b == v {
                    Some((id, a))
                } else {
                    None
                }
            })
            .collect()
    };
    let kinds = [
        "no_left_turn",
        "no_right_turn",
        "no_straight_on",
        "no_u_turn",
        "only_straight_on",
        "only_left_turn",
    ];
    let mut rels = Vec::new();
    for k in 0..40 {
        let v = node(1 + (rng.next() % 5) as i64, 1 + (rng.next() % 5) as i64);
        let inc = at(v);
        let from = inc[(rng.next() % inc.len() as u64) as usize];
        let kind = kinds[(rng.next() % kinds.len() as u64) as usize];
        if k % 4 == 3 {
            // by a way: from, the block on to the next node, then a block
            // out of that node
            let via = inc[(rng.next() % inc.len() as u64) as usize];
            if via.0 == from.0 {
                continue;
            }
            let out = at(via.1);
            let to = out[(rng.next() % out.len() as u64) as usize];
            if to.0 == via.0 {
                continue;
            }
            let member = Member {
                kind: MemberKind::Way,
                id: via.0,
                role: "via".into(),
            };
            rels.push(restriction_rel(k, kind, from.0, member, to.0));
        } else {
            let to = inc[(rng.next() % inc.len() as u64) as usize];
            if to.0 == from.0 && kind.starts_with("only_") {
                continue;
            }
            let member = Member {
                kind: MemberKind::Node,
                id: v,
                role: "via".into(),
            };
            rels.push(restriction_rel(k, kind, from.0, member, to.0));
        }
    }
    network_from_extract(extract_of(&pos, ways, rels))
}

/// On random restricted grids, between random points (all pairs, two
/// limits): the matrix's car seconds equal the brute force's
/// ([`brute_car_states`]); and the matrix is the same on any number of
/// threads.
#[test]
fn car_matrices_equal_a_brute_force_search_on_restricted_grids() {
    use crate::street::router::ModeGraph;
    let (mut checked, mut restricted) = (0, 0);
    for seed in [7, 2019, 31337] {
        let net = restricted_grid(seed);
        assert!(net.n_restrictions() >= 15, "{}", net.n_restrictions());
        restricted += net.n_restrictions();
        let g = ModeGraph::with_speeds(&net, Mode::Car, 3.6, 12.0, 2);
        assert!(g.java_order);
        let mut rng = crate::street::link::tests::Rng(seed + 1);
        let pts: Vec<Pt> = (0..30)
            .map(|_| (0.006 * rng.unit(), 0.006 * rng.unit()))
            .collect();
        let splits: Vec<Split> = pts.iter().map(|&p| split(&net, p)).collect();
        for limit in [4 * 3600, 150] {
            for so in &splits {
                let best = brute_car_states(&net, &g, so, limit);
                let m = matrix_car_seconds(&net, &g, so, &splits, limit);
                for (sd, m) in splits.iter().zip(m) {
                    let Some(m) = m else { continue };
                    assert_eq!(m, brute_car_seconds(&net, &g, &best, sd), "seed {seed}");
                    checked += 1;
                }
            }
        }
        let mats: Vec<_> = [1, 0, 3]
            .into_iter()
            .map(|n_threads| {
                crate::street::router::street_travel_time_matrix(
                    &net,
                    &pts,
                    &pts,
                    Mode::Car,
                    &crate::street::RouteParams {
                        n_threads,
                        ..Default::default()
                    },
                )
                .unwrap()
            })
            .collect();
        assert_eq!(mats[0], mats[1]);
        assert_eq!(mats[0], mats[2]);
    }
    assert!(checked > 4000, "{checked}");
    eprintln!("{checked} pairs on grids with {restricted} restrictions in all");
}
