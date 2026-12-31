//! The hierarchy against the search it stands in for, on thousands of
//! small networks drawn at random, for every pair of places.

use super::check::cost;
use super::*;
use crate::street::flags::{ALLOWS_CAR, LINK, LINKABLE, RESTRICTION_START};
use crate::street::link::tests::{jittered_grid, Rng};
use crate::street::p2p::{Req, Router};
use crate::street::restrictions::Rule;
use crate::street::Mode;
use crate::Network;

fn below(rng: &mut Rng, n: usize) -> usize {
    (rng.next() % n as u64) as usize
}

fn chance(rng: &mut Rng, one_in: usize) -> bool {
    below(rng, one_in) == 0
}

/// A network of a few vertices and streets between them, drawn at random:
/// parallel streets, streets that end where they start, streets of no
/// length, one-way streets, connectors, turns of every cost, and turn
/// restrictions of both kinds along walks of up to five edges, which
/// overlap, repeat edges and start on connectors and closed edges. Nothing
/// of it has a place on the map: only the edges and their costs matter to
/// the searches.
pub(crate) fn random_network(rng: &mut Rng) -> StreetNetwork {
    let nv = 2 + below(rng, 7);
    let np = nv + below(rng, 2 * nv);
    let mut net = StreetNetwork {
        v_lat: vec![0; nv].into(),
        v_lon: vec![0; nv].into(),
        v_flags: vec![0; nv].into(),
        ..StreetNetwork::default()
    };
    // few different lengths and one speed most of the time make ties
    let plain = chance(rng, 2);
    for k in 0..np {
        // a street from each vertex, so that most of it hangs together
        let from = if k < nv { k } else { below(rng, nv) };
        net.pair_from.push(from as u32);
        net.pair_to.push(below(rng, nv) as u32);
        net.pair_length_mm.push(match below(rng, 8) {
            0 => 0,
            1 => 1,
            _ if plain => 10_000 * (1 + below(rng, 3) as i32),
            _ => below(rng, 400_000) as i32,
        });
        net.pair_way.push(k as i64);
        net.pair_class.push(4);
        net.pair_geom.push([0, 0]);
        let bearing = |rng: &mut Rng| {
            if plain {
                (64 * below(rng, 4)) as u8 as i8
            } else {
                rng.next() as i8
            }
        };
        net.pair_in_brad.push(bearing(rng));
        net.pair_out_brad.push(bearing(rng));
        let link = chance(rng, 6);
        let open = if link {
            [true, true]
        } else {
            match below(rng, 6) {
                0 => [true, false],
                1 => [false, true],
                _ => [true, true],
            }
        };
        for open in open {
            let mut f = if link { LINK } else { LINKABLE };
            if open {
                f |= ALLOWS_CAR;
            }
            net.edge_flags.push(f);
            net.edge_speed_cms.push(if plain {
                1000
            } else {
                100 + below(rng, 3000) as i16
            });
        }
    }
    crate::street::build::build_adjacency(&mut net);
    for i in 0..below(rng, 7) {
        // a walk over the edges, whatever a car may do on them
        let mut walk = vec![below(rng, 2 * np) as u32];
        let steps = [1, 1, 2, 2, 3, 4][below(rng, 6)];
        while walk.len() <= steps {
            let out = net.out_edges(net.edge_to(*walk.last().unwrap() as usize));
            if out.is_empty() {
                break;
            }
            walk.push(out[below(rng, out.len())]);
        }
        if walk.len() < 2 {
            continue;
        }
        net.restrictions.push(Rule {
            relation: i as i64,
            only: chance(rng, 3),
            from_edge: walk[0],
            via_edges: &walk[1..walk.len() - 1],
            to_edge: walk[walk.len() - 1],
        });
    }
    net.restriction_starts = net.restrictions.starts().into();
    for r in net.restrictions.iter() {
        net.edge_flags[r.from_edge as usize] |= RESTRICTION_START;
    }
    net
}

/// A place on every pair a car may be on one way or both, as the points of
/// the driving directions are linked.
fn places(net: &StreetNetwork, rng: &mut Rng) -> Vec<Split> {
    let mut out = Vec::new();
    for k in 0..net.pair_from.len() {
        let (a, b) = (net.edge_flags[2 * k], net.edge_flags[2 * k + 1]);
        if (a | b) & ALLOWS_CAR == 0 || a & LINK != 0 {
            continue;
        }
        let mm = net.pair_length_mm[k];
        let at = match below(rng, 4) {
            0 => 0,
            1 => mm,
            _ => below(rng, mm as usize + 1) as i32,
        };
        out.push(Split {
            edge: 2 * k as u32,
            vertex0: net.pair_from[k],
            vertex1: net.pair_to[k],
            distance0_mm: at,
            distance1_mm: mm - at,
            distance_to_edge_mm: below(rng, 30_000) as i32,
            seg: 0,
            fixed_lat: 0,
            fixed_lon: 0,
        });
    }
    out
}

fn router<'a>(net: &'a StreetNetwork, o: &Split, heading: Option<u32>, limit: i32) -> Router<'a> {
    let mut r = Router::new(net, Mode::Car, Req::new(3.6, 12.0, 2), false);
    r.time_limit = limit;
    // the lengths are not those of any map, so no distance on one bounds
    // them
    r.no_estimate = true;
    r.set_origin_heading(*o, heading);
    r
}

/// What the comparisons met, to see that they are about something.
#[derive(Default, Debug)]
struct Seen {
    trips: usize,
    /// Of these, those that end at a junction their destination is at, on a
    /// street that they may not go onto, or not without a turn.
    there: usize,
    /// Of these, those that start or end on a one-way street.
    one_way: usize,
    none: usize,
    /// Trips a limit makes slower than with none.
    slowed: usize,
    extra_nodes: usize,
    shortcuts: usize,
}

fn compare(net: &StreetNetwork, rng: &mut Rng, seen: &mut Seen, seed: u64) {
    let never = CancelToken::new();
    let (h, made) = CarHierarchy::of(net, 1, &never, |_, _| ()).unwrap();
    seen.extra_nodes += made.extra_nodes;
    seen.shortcuts += made.shortcuts;
    let mut s = Scratch::new();
    let to = places(net, rng);
    let open = |e: u32| net.edge_flags[e as usize] & ALLOWS_CAR != 0;
    let both = |s: &Split| open(s.edge) && open(s.edge + 1);
    // with a heading or, where there are two ways, without
    let mut from: Vec<(Split, Option<u32>)> = Vec::new();
    from.extend(to.iter().filter(|o| both(o)).map(|&o| (o, None)));
    for o in places(net, rng) {
        let ways = [o.edge, o.edge + 1].into_iter().filter(|&e| open(e));
        from.extend(ways.map(|e| (o, Some(e))));
    }
    for (o, heading) in &from {
        for d in &to {
            // as `at_ends` says by the map, which these have none of
            let there = match both(d) {
                true => [false; 2],
                false => [d.distance0_mm == 0, d.distance1_mm == 0],
            };
            let mut free = None;
            // no limit, then one that cuts close to the trip
            for _ in 0..4 {
                let limit = free.map_or(0, |t: i32| 1 + below(rng, t as usize + 1) as i32);
                let mut plain = router(net, o, *heading, limit);
                plain.set_there(there);
                plain.set_destination(*d);
                plain.route();
                let want = plain.final_state(d).map(|i| plain.states[i as usize].dur);
                let mut replay = router(net, o, *heading, limit);
                replay.set_there(there);
                let starts = replay.starts();
                let got = h.trip(net, &starts, (d, there), limit, &mut s);
                let about =
                    || format!("seed {seed}, {o:?} {heading:?} to {d:?}, limit {limit}: {got:?}");
                assert_eq!(got.as_ref().map(|t| t.secs), want, "{}", about());
                let Some(trip) = &got else {
                    seen.none += 1;
                    continue;
                };
                seen.trips += 1;
                seen.slowed += usize::from(free.is_some_and(|f| f < trip.secs));
                if limit == 0 {
                    free = Some(trip.secs);
                }
                let start = *starts.iter().find(|x| x.0 == trip.edges[0]).unwrap();
                assert_eq!(cost(net, trip, start, d, there), want, "{}", about());
                let last = replay.drive(trip, d).expect("a trip the search may take");
                assert_eq!(Some(replay.states[last as usize].dur), want);
                let on = replay.path(last);
                assert_eq!(on.len(), trip.edges.len() + 1);
                let ends_there = there[trip.onto as usize % 2];
                seen.there += usize::from(ends_there);
                assert!(open(trip.onto) || ends_there);
                assert!(trip.edges.iter().all(|&e| open(e)));
                seen.one_way += usize::from(!both(o) || !both(d));
            }
        }
    }
}

#[test]
fn trips_equal_the_search_on_random_networks() {
    let n = std::env::var("PEABIRU_RANDOM_NETWORKS")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(3_000);
    let mut seen = Seen::default();
    for seed in 1..=n {
        let mut rng = Rng(u64::wrapping_mul(seed, 0x9e37_79b9_7f4a_7c15));
        let net = random_network(&mut rng);
        compare(&net, &mut rng, &mut seen, seed);
    }
    println!("{seen:?}");
    assert!(seen.trips > 100_000 && seen.none > 1_000 && seen.slowed > 1_000);
    assert!(seen.one_way > 100_000 && seen.there > 100_000);
    assert!(seen.extra_nodes > 1_000 && seen.shortcuts > 10_000);
}

/// The seconds left that a search aims by, against the trips to a place at
/// the junction: never more, whatever turn restriction the car is in the
/// middle of, and the same where it is in none.
#[test]
fn the_seconds_left_to_a_junction_are_those_of_the_trips() {
    let (mut same, mut less, mut none) = (0, 0, 0);
    for seed in 1..=400 {
        let mut rng = Rng(u64::wrapping_mul(seed, 0x9e37_79b9_7f4a_7c15));
        let net = random_network(&mut rng);
        let (h, _) = CarHierarchy::of(&net, 1, &CancelToken::new(), |_, _| ()).unwrap();
        let mut s = Scratch::new();
        let at = |k: usize| Split {
            edge: 2 * k as u32,
            vertex0: net.pair_from[k],
            vertex1: net.pair_to[k],
            distance0_mm: 0,
            // nothing gets there from the other end
            distance1_mm: i32::MAX,
            distance_to_edge_mm: 0,
            seg: 0,
            fixed_lat: 0,
            fixed_lon: 0,
        };
        // one junction, then two; a car does not go through connectors
        let streets = 0..net.pair_from.len();
        let streets = streets.filter(|&k| net.edge_flags[2 * k] & LINK == 0);
        let streets: Vec<usize> = streets.collect();
        for &k in &streets {
            let ks = [k, streets[below(&mut rng, streets.len())]];
            for ks in [&ks[..1], &ks[..]] {
                let junctions: Vec<usize> = ks.iter().map(|&k| net.pair_from[k] as usize).collect();
                let mut left = SecondsTo::new(&h, &net, &junctions);
                for e in 0..net.n_edges() as u32 {
                    let mut trip = |k: usize| {
                        let trip = h.trip(&net, &[(e, 0)], (&at(k), [true, false]), 0, &mut s);
                        trip.map(|t| t.secs as u32)
                    };
                    let trip = ks.iter().filter_map(|&k| trip(k)).min();
                    let left = left.after(e);
                    if h.nodes_on(&net, e).count() == 1 {
                        assert_eq!(left, trip, "seed {seed}, edge {e} to {junctions:?}");
                        same += usize::from(trip.is_some());
                        none += usize::from(trip.is_none());
                    } else if let Some(trip) = trip {
                        assert!(left.is_some_and(|l| l <= trip));
                        less += usize::from(left != Some(trip));
                    }
                }
            }
        }
    }
    println!("{same} the same, {none} without a way, {less} less");
    assert!(same > 50_000 && none > 5_000, "{same} {none}");
}

/// The network with its hierarchy, over so many threads.
fn with_hierarchy(net: StreetNetwork, n_threads: usize) -> Network {
    let mut net = Network::new(net, crate::TransitLayer::default());
    let made = net.make_car_hierarchy(n_threads, &CancelToken::new(), |_, _| ());
    assert!(made.is_some() && net.has_car_hierarchy());
    net
}

/// A town of `n` by `n` blocks.
fn town(n: usize, seed: u64) -> StreetNetwork {
    let ex = jittered_grid(&mut Rng(seed), n, -8.0, -34.9, 0.001);
    crate::street::build::network_from_extract(ex)
}

#[test]
fn the_hierarchy_is_the_same_with_any_number_of_threads() {
    let net = town(40, 3);
    let one = with_hierarchy(net.clone(), 1);
    for n in [2, 3, 0] {
        let many = with_hierarchy(net.clone(), n);
        assert!(one.street().car_hierarchy == many.street().car_hierarchy);
        assert_eq!(one.to_bytes(), many.to_bytes());
    }
}

#[test]
fn a_cancelled_contraction_leaves_the_network_as_it_was() {
    let mut net = Network::new(town(20, 5), crate::TransitLayer::default());
    let stop = CancelToken::new();
    let mut rounds = 0;
    let made = net.make_car_hierarchy(1, &stop, |done, all| {
        assert!(done <= all);
        rounds += 1;
        if rounds == 3 {
            stop.cancel();
        }
    });
    assert!(made.is_none() && rounds == 3 && !net.has_car_hierarchy());
    // the same from the build
    let Some(dir) = crate::sample_data::spo() else {
        return;
    };
    let mut opts = crate::BuildOptions {
        cancel: stop,
        ..crate::BuildOptions::default()
    };
    // nothing else of a build looks at it
    assert!(crate::build_from_dir(dir, &opts).is_ok());
    opts.car_hierarchy = true;
    let e = crate::build_from_dir(dir, &opts).expect_err("cancelled");
    assert!(e.is_cancelled());
    assert_eq!(e.to_string(), "the build was cancelled");
}

/// A network a car can go nowhere on, and one of nothing.
#[test]
fn a_network_without_cars_has_an_empty_hierarchy() {
    let mut net = town(3, 1);
    for f in &mut net.edge_flags {
        *f &= !ALLOWS_CAR;
    }
    for net in [net, StreetNetwork::default()] {
        let n = net.n_edges();
        let net = with_hierarchy(net, 0);
        let h = net.street().car_hierarchy.as_ref().unwrap();
        assert!(h.edge.is_empty() && h.plain[..] == vec![NONE; n]);
        assert_eq!((h.up.len(), h.down.len()), (0, 0));
        let back = Network::from_bytes(&net.to_bytes()).unwrap();
        assert!(back.street().car_hierarchy == net.street().car_hierarchy);
    }
}

type Pt = (f64, f64);

/// Car itineraries and driving directions on a network with the hierarchy
/// against the same without it: the same pairs have a trip, of the same
/// seconds. Returns how many trips there were.
fn same_trips(plain: &Network, fast: &Network, o: &[Pt], d: &[Pt], limits: &[i32]) -> usize {
    assert!(!plain.has_car_hierarchy() && fast.has_car_hierarchy());
    let mut n = 0;
    for &limit in limits {
        let p = crate::ItineraryParams {
            mode: Mode::Car,
            max_car_time: limit,
            max_trip_duration: limit,
            osm_link_ids: true,
            ..crate::ItineraryParams::default()
        };
        let trips = |net: &Network| crate::detailed_itineraries(net, o, d, &p).unwrap();
        for (i, (a, b)) in trips(plain).iter().zip(&trips(fast)).enumerate() {
            let seconds = |t: &[crate::Itinerary]| -> Vec<i32> {
                t.iter().map(|t| t.total_duration_s).collect()
            };
            assert_eq!(seconds(a), seconds(b), "pair {i}, {limit} min");
            n += a.len();
        }
        if plain.has_street_names() {
            let p = crate::DrivingParams {
                max_car_time: limit,
                max_trip_duration: limit,
                ..crate::DrivingParams::default()
            };
            let told = |net: &Network| -> Vec<(bool, i32)> {
                let told = crate::driving_directions(net, o, d, &p).unwrap();
                let seconds = |m: &Vec<crate::Maneuver>| m.iter().map(|m| m.duration).sum();
                told.iter().map(|m| (m.is_empty(), seconds(m))).collect()
            };
            assert_eq!(told(plain), told(fast), "{limit} min");
        }
    }
    eprintln!("{n} trips of {} pairs, {} limits", o.len(), limits.len());
    // the hierarchy answered: the tables of the search were never made
    assert!(plain.street().car_bound.get().is_some());
    assert!(fast.street().car_bound.get().is_none());
    n
}

/// Trips that start with a bearing, on the two networks of [`same_trips`]:
/// the same pairs have one, of the same seconds, by the hierarchy alone and
/// by the search, whatever the accuracy. And against the trips without, where
/// a bearing and the opposite one meet the place that is met without: they
/// are the trips of the two directions, the faster of which is the trip
/// without. Returns the trips compared, how many are slower for their
/// bearing, and how many start on a one-way street.
fn same_trips_by_bearing(
    plain: &Network,
    fast: &Network,
    o: &[Pt],
    d: &[Pt],
    limit: i32,
    rng: &mut Rng,
) -> (usize, usize, usize) {
    use crate::itinerary::{direct_way, via::ViaOrders, DirectRoute, Drive};
    use crate::Bearing;
    let p = crate::ItineraryParams {
        mode: Mode::Car,
        max_car_time: limit,
        max_trip_duration: limit,
        ..crate::ItineraryParams::default()
    };
    let mut scratch = Vec::new();
    let mut trip = |net: &Network, a: Pt, bearing, b: Pt, search: bool| {
        let via = &mut ViaOrders::default();
        let net = net.street();
        let drive = Some(Drive { bearing, search });
        let way = direct_way(net, &p, a, b, &mut scratch, via, drive);
        let way = way.expect("the hierarchy answers")?;
        let first = match &way.route {
            DirectRoute::Along(a) => a.edge,
            DirectRoute::Search(last) => {
                let path = way.router.path(*last);
                way.router.states[path[0] as usize].back_edge as u32
            }
        };
        Some((way.seconds(), first))
    };
    let (mut trips, mut slower, mut one_way, mut same) = (0, 0, 0, 0);
    for (i, (&a, &b)) in o.iter().zip(d).enumerate() {
        let what = format!("pair {i}, {limit} min");
        let of = |t: Option<(i32, u32)>| t.map(|t| t.0);
        let free = of(trip(plain, a, None, b, true));
        let degrees = 360.0 * rng.unit();
        let accuracy = [1.0, 5.0, 10.0, 40.0][below(rng, 4)];
        let met = |bearing| {
            let snap = crate::SnapParams { bearing };
            crate::snap_to_street(fast, a.0, a.1, &snap).unwrap()
        };
        let place = |s: &crate::StreetPosition| (s.edge_id / 2, s.lat, s.lon);
        let without = met(None);
        let mut same_place = true;
        let mut each = Vec::new();
        for degrees in [degrees, (degrees + 180.0) % 360.0] {
            let bearing = Bearing {
                accuracy,
                ..Bearing::new(degrees)
            };
            let slow = trip(plain, a, Some(bearing), b, true);
            let quick = trip(fast, a, Some(bearing), b, false);
            assert_eq!(of(quick), of(slow), "{what}, {degrees}");
            let on = met(Some(bearing));
            same_place &= on.as_ref().map(place) == without.as_ref().map(place);
            if let Some(on) = on {
                let flags = &fast.street().edge_flags;
                let back = flags[(on.edge_id ^ 1) as usize] & ALLOWS_CAR != 0;
                assert!(on.bearing_agrees || !back);
                one_way += usize::from(slow.is_some() && !back);
                for first in [slow, quick].into_iter().flatten() {
                    assert_eq!(first.1, on.edge_id, "{what}, {degrees}");
                }
            }
            trips += usize::from(slow.is_some());
            slower += usize::from(slow.is_some() && of(slow) > free);
            each.push(of(slow));
        }
        // one of them may be sent to another street, where it has no trip in
        // time to the one-way street of its destination
        if same_place {
            same += 1;
            let net = plain.street();
            let to = crate::street::link::find_split_driving(net, b.0, b.1, &mut Vec::new());
            if to.is_some_and(|to| crate::street::link::is_one_way(net, &to)) {
                assert!(each.contains(&free), "{what}: {each:?}, {free:?}");
            } else {
                assert_eq!(each.into_iter().flatten().min(), free, "{what}");
            }
        }
    }
    eprintln!(
        "{trips} trips with a bearing, {slower} slower for it, {one_way} from one-way streets, \
         {same} pairs whose street is that without, {limit} min"
    );
    assert!(same > 0);
    assert!(fast.street().car_bound.get().is_none());
    (trips, slower, one_way)
}

fn all_pairs(pts: &[Pt]) -> (Vec<Pt>, Vec<Pt>) {
    pts.iter()
        .flat_map(|&a| pts.iter().map(move |&b| (a, b)))
        .unzip()
}

#[test]
fn itineraries_and_directions_on_the_sample_take_the_same_seconds() {
    let Some(dir) = crate::sample_data::spo() else {
        return;
    };
    let mut opts = crate::BuildOptions {
        street_names: true,
        ..crate::BuildOptions::default()
    };
    let plain = crate::build_from_dir(dir, &opts).unwrap();
    opts.car_hierarchy = true;
    let fast = crate::build_from_dir(dir, &opts).unwrap();
    let mut rng = Rng(14);
    let pts: Vec<Pt> = (0..40)
        .map(|_| (-23.565 + 0.027 * rng.unit(), -46.647 + 0.035 * rng.unit()))
        .collect();
    let (o, d) = all_pairs(&pts);
    assert!(same_trips(&plain, &fast, &o, &d, &[5, 10, 60]) > 2_000);
    for limit in [10, 60] {
        let (trips, slower, _) = same_trips_by_bearing(&plain, &fast, &o, &d, limit, &mut rng);
        assert!(trips > 1_000 && slower > 200, "{trips} {slower}");
    }

    // with public transport too, the direct trip has the time limit of the
    // car alone
    let p = crate::ItineraryParams {
        mode: Mode::Car,
        transit_modes: vec![crate::TransitMode::Bus],
        date: 20190513,
        departure_time: 14 * 3600,
        max_car_time: 12,
        max_trip_duration: 60,
        ..crate::ItineraryParams::default()
    };
    let (o, d) = all_pairs(&pts[..20]);
    let trips = |net: &Network| -> Vec<Vec<(i32, usize)>> {
        let trips = crate::detailed_itineraries(net, &o, &d, &p).unwrap();
        let what = |t: &crate::Itinerary| (t.total_duration_s, t.legs.len());
        trips.iter().map(|t| t.iter().map(what).collect()).collect()
    };
    let (a, b) = (trips(&plain), trips(&fast));
    assert_eq!(a, b);
    let direct = a.iter().flatten().filter(|t| t.1 == 1).count();
    eprintln!("{direct} direct of {}", a.iter().flatten().count());
    assert!(direct > 100);
}

/// [`crate::DrivingParams::hierarchy_only`]: the same trips, an error where the
/// search would be made, and none of the tables of the network.
#[test]
fn directions_of_the_hierarchy_alone() {
    let mut t = crate::guidance::tests::Town::default();
    for k in 0..8 {
        let along = f64::from(k) * 100.0;
        let line = |f: fn(f64, f64) -> Pt| (0..8).map(|j| f(along, f64::from(j) * 100.0)).collect();
        let streets: [Vec<Pt>; 2] = [line(|a, b| (a, b)), line(|a, b| (b, a))];
        for (points, name) in streets.iter().zip(["Rua", "Avenida"]) {
            t.way(&format!("highway=residential|name={name} {k}"), points);
        }
    }
    let plain = Network::new(t.network(true), crate::TransitLayer::default());
    let fast = with_hierarchy(t.network(true), 1);
    let place = crate::guidance::tests::degrees;
    let (o, d) = all_pairs(&[(10.0, 110.0), (650.0, 390.0), (320.0, 700.0)].map(place));
    let mut p = crate::DrivingParams {
        bearings: vec![Some(crate::Bearing::new(200.0)); o.len()],
        ..crate::DrivingParams::default()
    };
    let any = crate::driving_directions(&fast, &o, &d, &p).unwrap();
    p.hierarchy_only = true;
    assert_eq!(crate::driving_directions(&fast, &o, &d, &p).unwrap(), any);
    assert!(any.iter().all(|m| m.len() > 1));
    let refused = |net: &Network, p: &crate::DrivingParams| {
        let e = crate::driving_directions(net, &o, &d, p).unwrap_err();
        assert!(net.street().car_bound.get().is_none());
        e.to_string()
    };
    assert_eq!(
        refused(&plain, &p),
        "hierarchy_only: this network was built without a car hierarchy: build it with \
         car_hierarchy"
    );
    let of_way = |speed: f32, lts| crate::Scenario {
        car_speed_scale: speed,
        lts,
        ..crate::Scenario::default()
    };
    let by_way = crate::LtsChange::ByWay(vec![(1, 4)]);
    for scenario in [
        of_way(0.5, crate::LtsChange::Unchanged),
        of_way(1.0, by_way),
    ] {
        let p = crate::DrivingParams {
            scenario,
            ..p.clone()
        };
        assert_eq!(
            refused(&fast, &p),
            "hierarchy_only: a scenario needs a network of its own: leave it out"
        );
    }
    // a hierarchy whose shortcuts go nowhere, as reading a file refuses
    let mut net = fast.street().clone();
    let mut h = CarHierarchy::clone(net.car_hierarchy.as_ref().unwrap());
    for side in [&mut h.up, &mut h.down] {
        for x in 0..h.edge.len() as u32 {
            for i in side.range(x) {
                side.mid[i] = x;
            }
        }
    }
    net.car_hierarchy = Some(std::sync::Arc::new(h));
    let damaged = Network::new(net, crate::TransitLayer::default());
    assert!(refused(&damaged, &p).contains("damaged"));
    p.hierarchy_only = false;
    let seconds = |m: &Vec<crate::Maneuver>| -> i32 { m.iter().map(|m| m.duration).sum() };
    let searched = crate::driving_directions(&damaged, &o, &d, &p).unwrap();
    assert!(searched.iter().map(seconds).eq(any.iter().map(seconds)));
    assert!(damaged.street().car_bound.get().is_some());
}

/// As the last, on grids with turn restrictions, through a saved network,
/// and with a scenario: one that changes the speeds of cars is searched,
/// on the same streets; one that changes levels of traffic stress alone
/// keeps the hierarchy.
#[test]
fn itineraries_with_turn_restrictions_and_scenarios() {
    let mut extra = 0;
    let mut with_bearing = (0, 0, 0);
    for seed in 1..=30 {
        let mut net = crate::street::p2p::tests::restricted_grid(seed);
        // a third of the blocks one-way, on two grids of three
        let mut ways = Rng(seed + 1000);
        for k in 0..net.pair_from.len() {
            if seed % 3 != 0 && below(&mut ways, 3) == 0 {
                net.edge_flags[2 * k + below(&mut ways, 2)] &= !ALLOWS_CAR;
            }
            if seed % 2 == 0 && below(&mut ways, 6) == 0 {
                net.edge_flags[2 * k] &= !LINKABLE;
                net.edge_flags[2 * k + 1] &= !LINKABLE;
            }
        }
        let (_, made) = CarHierarchy::of(&net, 1, &CancelToken::new(), |_, _| ()).unwrap();
        extra += made.extra_nodes;
        let mut rng = Rng(seed + 100);
        let pts: Vec<Pt> = (0..12)
            .map(|_| (0.006 * rng.unit(), 0.006 * rng.unit()))
            .collect();
        let (o, d) = all_pairs(&pts);
        let plain = Network::new(net.clone(), crate::TransitLayer::default());
        let fast = with_hierarchy(net, 2);
        let fast = Network::from_bytes(&fast.to_bytes()).unwrap();
        same_trips(&plain, &fast, &o, &d, &[1, 2, 120]);
        for limit in [2, 120] {
            let n = same_trips_by_bearing(&plain, &fast, &o, &d, limit, &mut rng);
            let sum = with_bearing;
            with_bearing = (sum.0 + n.0, sum.1 + n.1, sum.2 + n.2);
        }

        let lts = crate::Scenario {
            lts: crate::LtsChange::ByWay(vec![(100, 4)]),
            ..crate::Scenario::default()
        };
        let slower = crate::Scenario {
            car_speed_scale: 0.5,
            ..crate::Scenario::default()
        };
        for (scenario, kept) in [(lts, true), (slower, false)] {
            let of = |net: &Network| scenario.apply(net.street()).unwrap().unwrap();
            assert_eq!(of(&fast).car_hierarchy.is_some(), kept);
            let p = crate::ItineraryParams {
                mode: Mode::Car,
                scenario: scenario.clone(),
                ..crate::ItineraryParams::default()
            };
            let trips = |net: &Network| -> Vec<Option<i32>> {
                let trips = crate::detailed_itineraries(net, &o, &d, &p).unwrap();
                let seconds = |t: &Vec<crate::Itinerary>| t.first().map(|t| t.total_duration_s);
                trips.iter().map(seconds).collect()
            };
            assert_eq!(trips(&plain), trips(&fast));
        }
    }
    assert!(extra > 100, "{extra}");
    eprintln!("{with_bearing:?}");
    assert!(with_bearing.0 > 8_000 && with_bearing.1 > 2_000 && with_bearing.2 > 1_500);
}

/// On the Porto Alegre sample, every pair of 60 points (when it is there).
#[test]
fn itineraries_on_a_city_take_the_same_seconds() {
    let Some(dir) = crate::sample_data::poa() else {
        return;
    };
    let mut opts = crate::BuildOptions::default();
    let plain = crate::build_from_dir(&dir, &opts).unwrap();
    opts.car_hierarchy = true;
    let fast = crate::build_from_dir(&dir, &opts).unwrap();
    let mut rng = Rng(7);
    let pts: Vec<Pt> = (0..60)
        .map(|_| (-30.11 + 0.11 * rng.unit(), -51.24 + 0.11 * rng.unit()))
        .collect();
    let (o, d) = all_pairs(&pts);
    assert!(same_trips(&plain, &fast, &o, &d, &[10, 60]) > 3_000);
    let (trips, slower, _) = same_trips_by_bearing(&plain, &fast, &o, &d, 60, &mut rng);
    assert!(trips > 3_000 && slower > 1_000, "{trips} {slower}");
}

/// Shortcuts that go round in circles, which reading a file refuses, put
/// in a hierarchy all the same: a query ends, in a way without nodes, and
/// the itinerary is the search's.
#[test]
fn unpacking_ends_whatever_the_shortcuts_are() {
    let plain = Network::new(town(8, 2), crate::TransitLayer::default());
    let good = with_hierarchy(town(8, 2), 1);
    assert_eq!(
        good.street()
            .car_hierarchy
            .as_ref()
            .unwrap()
            .check_steps(good.street()),
        Ok(())
    );
    let mut rng = Rng(77);
    let pts: Vec<Pt> = (0..8)
        .map(|_| (-8.0 + 0.007 * rng.unit(), -34.9 + 0.007 * rng.unit()))
        .collect();
    let (o, d) = all_pairs(&pts);
    let p = crate::ItineraryParams {
        mode: Mode::Car,
        ..crate::ItineraryParams::default()
    };
    let seconds = |net: &Network| -> Vec<Option<i32>> {
        let trips = crate::detailed_itineraries(net, &o, &d, &p).unwrap();
        let first = |t: &Vec<crate::Itinerary>| t.first().map(|t| t.total_duration_s);
        trips.iter().map(first).collect()
    };
    let right = seconds(&plain);
    let n = good.street().car_hierarchy.as_ref().unwrap().edge.len() as u32;
    let mut lost = 0;
    for round in 0..200 {
        let mut net = good.street().clone();
        let mut h = CarHierarchy::clone(net.car_hierarchy.as_ref().unwrap());
        for side in [&mut h.up, &mut h.down] {
            for x in 0..n {
                for i in side.range(x) {
                    match round % 4 {
                        // round by the node itself, by the other end, by
                        // any node, and by any for one arc in 20
                        0 => side.mid[i] = x,
                        1 => side.mid[i] = side.arcs[i][0],
                        2 => side.mid[i] = (rng.next() % u64::from(n)) as u32,
                        _ if rng.next() % 20 == 0 => {
                            side.mid[i] = (rng.next() % u64::from(n)) as u32;
                        }
                        _ => {}
                    }
                }
            }
        }
        let (mut scratch, mut links) = (Scratch::new(), Vec::new());
        for (&a, &b) in o.iter().zip(&d) {
            let mut on = |p: Pt| {
                crate::street::link::find_split(&net, p.0, p.1, Mode::Car, &mut links).unwrap()
            };
            let (a, b) = (on(a), on(b));
            let starts = [(a.edge, 3), (a.edge + 1, 4)];
            let trip = h
                .trip(&net, &starts, (&b, [false; 2]), 0, &mut scratch)
                .unwrap();
            assert!(trip.edges.len() <= n as usize);
            lost += usize::from(trip.edges.is_empty());
        }
        net.car_hierarchy = Some(std::sync::Arc::new(h));
        assert_eq!(
            seconds(&Network::new(net, crate::TransitLayer::default())),
            right
        );
    }
    assert!(lost > 1_000, "{lost}");
}
