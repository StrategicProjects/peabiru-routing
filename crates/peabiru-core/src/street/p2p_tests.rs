//! Car searches toward a destination return the fastest route: on small
//! networks made by hand where the straight way is slower than a detour,
//! with a turn restriction, after a street scenario that makes an edge
//! faster than any before, and on the Porto Alegre sample against a plain
//! search of the same edges and costs and against the travel-time matrix.

use super::{Req, Router};
use crate::itinerary::{detailed_itineraries_noted, ItineraryParams};
use crate::osm::pbf::{Extract, Member, MemberKind, Relation, Tags, Way};
use crate::street::build::network_from_extract;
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
/// edge at the destination, and on a network with turn restrictions for
/// the states inside them (where the matrix keeps the first state to
/// reach an edge, not the fastest, so the itinerary may be faster);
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
        let restricted = net.n_restrictions() > 0;
        assert!(
            (0..=1).contains(&diff) || restricted && diff < 0 && -diff <= 60,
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
/// sample, the matrix's seconds by R5's rule, with the turn onto the
/// destination's edge, with each direction's speed too, with the states
/// inside turn restrictions compared by time, and the itinerary's seconds;
/// CSV to `PEABIRU_CARGAP_OUT`.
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
    let mut b = Search::new(net);
    b.fastest_restricted = true;
    let mut csv = String::from("o,d,same_edge,r5,turn_fwd,own,fastest,itin,restricted_net\n");
    let restricted = net.n_restrictions() > 0;
    for (i, so) in splits.iter().enumerate().take(n_origins) {
        let Some(so) = so else { continue };
        route(net, &g, so, 4 * 3600, &mut a);
        route(net, &g, so, 4 * 3600, &mut b);
        for (j, sd) in splits.iter().enumerate() {
            let Some(sd) = sd else { continue };
            if i == j {
                continue;
            }
            let [r5, tf, own] = car_breakdown(net, &g, sd, &a);
            let [_, _, fastest] = car_breakdown(net, &g, sd, &b);
            let off = crate::itinerary::geom::off_street_s(sd, walk);
            let it = car_search(net, so, sd, How::Estimate).map_or(-1, |(t, _)| t + off);
            let f = |x: i64| if x == i64::MAX { -1 } else { x };
            csv.push_str(&format!(
                "{i},{j},{},{},{},{},{},{it},{restricted}\n",
                u8::from(so.edge == sd.edge),
                f(r5),
                f(tf),
                f(own),
                f(fastest)
            ));
        }
    }
    std::fs::write(out, csv).unwrap();
}
