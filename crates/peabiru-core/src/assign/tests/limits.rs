//! The capacity as a limit (`AssignParams::capacity_limit`): on hand-made
//! feeds whose every number is worked out by hand, against a brute force
//! (the same rule, followed traveller group by group with a router that
//! tries every sequence of vehicles), and the sums that have to hold on
//! the sample networks.

use super::*;
use crate::{CapacityRule, VehicleCapacity};

/// A feed on the grid of the hand-made networks: per route its id, its
/// direction and its trips `(trip_id, [(stop, time)])`.
type Line<'a> = (&'a str, Option<u8>, Vec<(&'a str, Vec<(&'a str, i32)>)>);

fn feed(lines: &[Line], frequencies: Option<&str>) -> Network {
    let mut routes =
        String::from("route_id,agency_id,route_short_name,route_long_name,route_type\n");
    let mut trips = String::from("route_id,service_id,trip_id,direction_id\n");
    let mut times = String::from("trip_id,arrival_time,departure_time,stop_id,stop_sequence\n");
    for (route, dir, list) in lines {
        routes += &format!("{route},AG,{route},{route},3\n");
        for (id, calls) in list {
            let d = dir.map(|d| d.to_string()).unwrap_or_default();
            trips += &format!("{route},WK,{id},{d}\n");
            for (k, (s, t)) in calls.iter().enumerate() {
                times += &format!("{id},{},{},{s},{}\n", hms(*t), hms(*t), k + 1);
            }
        }
    }
    grid_network(&routes, &trips, &times, frequencies)
}

const T8: i32 = 8 * H;

/// Origins: near A, near B, a block west of B; destinations: near C,
/// another near C.
fn points() -> (Points, Points) {
    (
        vec![at(1.2, 1.3), at(1.3, 4.8), at(1.0, 4.0)],
        vec![at(1.2, 8.8), at(1.4, 9.2)],
    )
}

/// One departure minute at 08:00, the capacity as a limit.
fn params(capacity: VehicleCapacity) -> AssignParams {
    let mut p = hand_params();
    p.time_window = 1;
    p.by_trip = true;
    p.capacity = Some(capacity);
    p.capacity_limit = true;
    p
}

fn route(id: &str, capacity: f64) -> CapacityRule {
    CapacityRule::Route {
        route_id: id.into(),
        direction_id: None,
        capacity,
    }
}

/// The load of the rows of the table of trips of a trip, by position.
fn trip_loads(t: &DemandAssignment, trip: &str) -> Vec<(u32, f64)> {
    let tr = t.trips.as_ref().unwrap();
    (0..tr.load.len())
        .filter(|&k| tr.trip_id[k] == trip)
        .map(|k| (tr.stop_sequence[k], tr.load[k]))
        .collect()
}

fn stop_denied(t: &DemandAssignment, stop: &str) -> f64 {
    let st = &t.stops;
    let k = st
        .stop_id
        .iter()
        .position(|s| s == &format!("hand:{stop}"))
        .unwrap_or_else(|| panic!("{stop} in {st:?}"));
    st.denied_boardings.as_ref().unwrap()[k]
}

/// `(denied_boardings, denied_travellers)` of a stop.
fn stop_refused(t: &DemandAssignment, stop: &str) -> (f64, f64) {
    let st = &t.stops;
    let k = st
        .stop_id
        .iter()
        .position(|s| s == &format!("hand:{stop}"))
        .unwrap_or_else(|| panic!("{stop} in {st:?}"));
    (
        st.denied_boardings.as_ref().unwrap()[k],
        st.denied_travellers.as_ref().unwrap()[k],
    )
}

/// `denied_travellers` against `denied_boardings` in a table: as long, never
/// more, both not negative.
fn check_travellers(boardings: &Option<Vec<f64>>, travellers: &Option<Vec<f64>>) {
    let (b, t) = (boardings.as_ref().unwrap(), travellers.as_ref().unwrap());
    assert_eq!(b.len(), t.len());
    for (k, (&b, &t)) in b.iter().zip(t).enumerate() {
        assert!(
            t >= 0.0 && t <= b * (1.0 + 1e-12) + 1e-12,
            "row {k}: {t} > {b}"
        );
        assert_eq!(b == 0.0, t == 0.0, "row {k}: {b} {t}");
    }
}

/// The sums that hold with the limit: those of any assignment, every load
/// within the capacity, the boardings refused counted the same in every
/// table, `served + not_served = assigned`, and the new columns as long
/// as their tables.
fn check_limit(t: &DemandAssignment) {
    check_conservation_limit(t);
    let s = &t.segments;
    let den = s.denied_boardings.as_ref().unwrap();
    assert_eq!(den.len(), s.load.len());
    for (k, f) in s.load_factor.as_ref().unwrap().iter().enumerate() {
        if let Some(f) = f {
            assert!(*f <= 1.0 + 1e-9, "segment {k}: load factor {f}");
        }
    }
    if let Some(tr) = &t.trips {
        let d = tr.denied_boardings.as_ref().unwrap();
        assert_eq!(d.len(), tr.load.len());
        for (k, f) in tr.load_factor.as_ref().unwrap().iter().enumerate() {
            if let Some(f) = f {
                assert!(*f <= 1.0 + 1e-9, "trip row {k}: load factor {f}");
            }
        }
        let a: f64 = d.iter().sum();
        let b: f64 = den.iter().sum();
        assert!(close(a, b), "{a} {b}");
    }
    for f in t.routes.max_load_factor.as_ref().unwrap().iter().flatten() {
        assert!(*f <= 1.0 + 1e-9);
    }
    let total: f64 = den.iter().sum();
    let at_stops: f64 = t.stops.denied_boardings.as_ref().unwrap().iter().sum();
    let by_route: f64 = t.routes.denied_boardings.as_ref().unwrap().iter().sum();
    assert!(close(total, at_stops) && close(total, by_route));
    let pr = &t.pairs;
    let (den, ns, extra) = (
        pr.denied.as_ref().unwrap(),
        pr.not_served.as_ref().unwrap(),
        pr.extra_time.as_ref().unwrap(),
    );
    for k in 0..pr.trips.len() {
        assert!(ns[k] >= 0.0 && ns[k] <= den[k] * (1.0 + 1e-12));
        assert!(den[k] <= pr.assigned[k] * (1.0 + 1e-12) + 1e-12);
        let served = pr.assigned[k] - ns[k];
        assert_eq!(pr.travel_time[k].is_some(), served > 1e-12, "pair {k}");
        assert_eq!(extra[k].is_some(), pr.travel_time[k].is_some());
        if den[k] == 0.0 {
            assert_eq!(extra[k], pr.travel_time[k].map(|_| 0.0));
        }
        if let Some(x) = extra[k] {
            assert!(x >= -1e-9, "pair {k}: extra {x}");
        }
    }
    // refused boardings: in every table at least as many as pairs refused
    assert!(total + 1e-9 >= den.iter().sum::<f64>());
    // travellers refused: at most the boardings refused, in every table;
    // over the stops at least the pairs refused (a traveller refused at two
    // stops counts at both)
    check_travellers(&t.stops.denied_boardings, &t.stops.denied_travellers);
    check_travellers(&s.denied_boardings, &s.denied_travellers);
    check_travellers(&t.routes.denied_boardings, &t.routes.denied_travellers);
    if let Some(tr) = &t.trips {
        check_travellers(&tr.denied_boardings, &tr.denied_travellers);
    }
    let travellers: f64 = t.stops.denied_travellers.as_ref().unwrap().iter().sum();
    let pairs: f64 = den.iter().sum();
    assert!(
        travellers + 1e-9 * travellers.max(1.0) >= pairs,
        "{travellers} {pairs}"
    );
}

/// [`check_conservation`] with the limit: rows of refusals alone (no load)
/// allowed, and the pairs whose trips are not served have no times.
fn check_conservation_limit(t: &DemandAssignment) {
    let mut c = t.clone();
    let pr = &mut c.pairs;
    let ns = pr.not_served.clone().unwrap();
    // the served trips stand for the assigned ones in the sums
    for k in 0..pr.trips.len() {
        pr.unassigned[k] += ns[k];
        pr.assigned[k] -= ns[k];
        if pr.assigned[k] <= 1e-12 * pr.trips[k].max(1.0) {
            pr.unassigned[k] += pr.assigned[k];
            pr.assigned[k] = 0.0;
        }
    }
    // the rows with no load
    let s = &mut c.segments;
    let keep: Vec<bool> = s.load.iter().map(|&l| l > 0.0).collect();
    macro_rules! filter {
        ($keep:expr, $v:expr) => {
            $v = $v
                .iter()
                .zip(&$keep)
                .filter(|(_, &k)| k)
                .map(|(x, _)| x.clone())
                .collect();
        };
    }
    filter!(keep, s.pattern);
    filter!(keep, s.route_id);
    filter!(keep, s.direction_id);
    filter!(keep, s.stop_sequence);
    filter!(keep, s.from_stop_id);
    filter!(keep, s.to_stop_id);
    filter!(keep, s.load);
    let st = &mut c.stops;
    let keep: Vec<bool> = (0..st.stop_id.len())
        .map(|k| st.boardings[k] > 0.0 || st.alightings[k] > 0.0)
        .collect();
    filter!(keep, st.stop_id);
    filter!(keep, st.boardings);
    filter!(keep, st.alightings);
    filter!(keep, st.transfers_in);
    filter!(keep, st.first_boardings);
    let r = &mut c.routes;
    let keep: Vec<bool> = r.boardings.iter().map(|&b| b > 0.0).collect();
    filter!(keep, r.route_id);
    filter!(keep, r.boardings);
    filter!(keep, r.max_load);
    // the rides of the trips not served stay in the loads: the first
    // boardings are those of every trip that boarded once
    check_conservation_rides(&c);
}

/// The sums of [`check_conservation`] on the vehicles alone (the pairs'
/// rides are not those of the trips served when some are not).
fn check_conservation_rides(t: &DemandAssignment) {
    let st = &t.stops;
    let sum = |v: &[f64]| v.iter().sum::<f64>();
    let scale = sum(&st.boardings).max(1.0);
    let near = |a: f64, b: f64| (a - b).abs() <= 1e-9 * scale;
    assert!(near(sum(&st.boardings), sum(&st.alightings)));
    assert!(near(sum(&st.boardings), sum(&t.routes.boardings)));
    for k in 0..st.stop_id.len() {
        assert!(near(
            st.boardings[k],
            st.transfers_in[k] + st.first_boardings[k]
        ));
    }
    let mut net: BTreeMap<&str, f64> = BTreeMap::new();
    let seg = &t.segments;
    for k in 0..seg.load.len() {
        *net.entry(&seg.from_stop_id[k]).or_insert(0.0) += seg.load[k];
        *net.entry(&seg.to_stop_id[k]).or_insert(0.0) -= seg.load[k];
    }
    for k in 0..st.stop_id.len() {
        let flow = net.remove(st.stop_id[k].as_str()).unwrap_or(0.0);
        assert!(
            near(flow, st.boardings[k] - st.alightings[k]),
            "{}",
            st.stop_id[k]
        );
    }
    assert!(net.values().all(|&v| near(v, 0.0)));
    let pr = &t.pairs;
    for k in 0..pr.trips.len() {
        let sum = pr.assigned[k] + pr.direct[k] + pr.unassigned[k];
        assert!(close(sum, pr.trips[k]), "pair {k}");
        if let (Some(total), Some(wait), Some(walk), Some(ride)) = (
            pr.travel_time[k],
            pr.wait_time[k],
            pr.walk_time[k],
            pr.ride_time[k],
        ) {
            assert!(close(total, wait + walk + ride), "pair {k}");
        }
    }
}

/// The excess of a full vehicle rides the next one, whose wait is counted;
/// those who do not fit in the last one within the limit are not served
/// (and are counted: assigned = served + not served).
#[test]
fn the_excess_rides_the_next_vehicle_and_the_rest_is_not_served() {
    let net = feed(
        &[(
            "L",
            Some(0),
            vec![
                ("l1", vec![("A", T8 + 10 * M), ("C", T8 + 20 * M)]),
                ("l2", vec![("A", T8 + 30 * M), ("C", T8 + 40 * M)]),
            ],
        )],
        None,
    );
    let (o, d) = points();
    let demand = [(0, 0, 25.0)];
    let p = params(VehicleCapacity::Uniform(10.0));
    let mut free = p.clone();
    free.capacity_limit = false;
    let plain = assign_demand(&net, &o, &d, &demand, &free).unwrap();
    assert_eq!(trip_loads(&plain, "l1"), [(1, 25.0)]);
    assert!(plain.segments.denied_boardings.is_none());
    assert!(plain.pairs.not_served.is_none() && plain.pairs.extra_time.is_none());

    let t = assign_demand(&net, &o, &d, &demand, &p).unwrap();
    check_limit(&t);
    assert_eq!(trip_loads(&t, "l1"), [(1, 10.0)]);
    assert_eq!(trip_loads(&t, "l2"), [(1, 10.0)]);
    // 15 refused by l1, 5 of them again by l2: 20 refusals of 15 travellers
    // at A, by the one pattern and route; each trip refused its own
    assert_eq!(stop_refused(&t, "A"), (20.0, 15.0));
    let tr = t.trips.as_ref().unwrap();
    assert_eq!(tr.denied_boardings.as_ref().unwrap(), &[15.0, 5.0]);
    assert_eq!(tr.denied_travellers.as_ref().unwrap(), &[15.0, 5.0]);
    assert_eq!(t.segments.denied_boardings.as_ref().unwrap(), &[20.0]);
    assert_eq!(t.segments.denied_travellers.as_ref().unwrap(), &[15.0]);
    assert_eq!(t.routes.denied_boardings.as_ref().unwrap(), &[20.0]);
    assert_eq!(t.routes.denied_travellers.as_ref().unwrap(), &[15.0]);
    let pr = &t.pairs;
    assert_eq!(pr.assigned, [25.0]);
    assert_eq!(pr.denied.as_ref().unwrap(), &[15.0]);
    assert_eq!(pr.not_served.as_ref().unwrap(), &[5.0]);
    // 10 travellers wait 20 minutes more, 10 none: 10 minutes in the mean
    // of the 20 served
    assert!(close(pr.extra_time.as_ref().unwrap()[0].unwrap(), 10.0));
    let before = plain.pairs.travel_time[0].unwrap();
    assert!(close(pr.travel_time[0].unwrap(), before + 10.0));
    assert!(close(
        pr.wait_time[0].unwrap(),
        plain.pairs.wait_time[0].unwrap() + 10.0
    ));
    assert_eq!(pr.walk_time, plain.pairs.walk_time);
    assert_eq!(pr.ride_time, plain.pairs.ride_time);
    let lf = t.segments.load_factor.as_ref().unwrap();
    assert_eq!(lf, &[Some(1.0)]);
    assert_eq!(t.segments.capacity.as_ref().unwrap(), &[Some(20.0)]);

    // with room for all, the tables without the limit, and zeros
    let mut big = p.clone();
    big.capacity = Some(VehicleCapacity::Uniform(25.0));
    let t = assign_demand(&net, &o, &d, &demand, &big).unwrap();
    check_limit(&t);
    let mut q = big.clone();
    q.capacity_limit = false;
    let same = assign_demand(&net, &o, &d, &demand, &q).unwrap();
    assert_eq!(format!("{:?}", without_limit(&t)), format!("{same:?}"));
    assert_eq!(t.pairs.extra_time.as_ref().unwrap(), &[Some(0.0)]);
    assert_eq!(t.stops.denied_boardings.as_ref().unwrap(), &[0.0, 0.0]);
    assert_eq!(t.stops.denied_travellers.as_ref().unwrap(), &[0.0, 0.0]);
}

/// A traveller refused at two stops: `L` runs A-B (08:10, 08:20) and, as
/// another pattern of the same route and direction, B-C (08:18, 08:28,
/// 08:40), 10 places a vehicle. 15 from A to C want 08:10 to B and 08:18 to
/// C; 8 from B want 08:18 too, and reach B first.
///
/// At A, 08:10 takes 10 and leaves 5, who take 08:20 and 08:28. At B,
/// 08:18 takes the 8 from B (there first) and 2 of the 10 from A: 8 are
/// refused and take 08:28, where they come before the 5 (at B since 08:15
/// against 08:25): 2 of the 5 fit, 3 are refused and take 08:40. So A
/// refuses 5 travellers once; B refuses 8 + 3 = 11, each once; the route
/// refuses 16 boardings of 13 travellers (the 3 at both stops); the pairs
/// have 5 + 8 = 13 refused, and over the stops 16 = 13 + 3.
#[test]
fn a_traveller_refused_at_two_stops() {
    let net = feed(
        &[(
            "L",
            Some(0),
            vec![
                ("ab1", vec![("A", T8 + 10 * M), ("B", T8 + 15 * M)]),
                ("ab2", vec![("A", T8 + 20 * M), ("B", T8 + 25 * M)]),
                ("bc1", vec![("B", T8 + 18 * M), ("C", T8 + 25 * M)]),
                ("bc2", vec![("B", T8 + 28 * M), ("C", T8 + 35 * M)]),
                ("bc3", vec![("B", T8 + 40 * M), ("C", T8 + 50 * M)]),
            ],
        )],
        None,
    );
    let (o, d) = points();
    let demand = [(0, 0, 15.0), (1, 0, 8.0)];
    let p = params(VehicleCapacity::Uniform(10.0));
    let mut free = p.clone();
    free.capacity_limit = false;
    let plain = assign_demand(&net, &o, &d, &demand, &free).unwrap();
    assert_eq!(trip_loads(&plain, "ab1"), [(1, 15.0)]);
    assert_eq!(trip_loads(&plain, "bc1"), [(1, 23.0)]);

    let t = assign_demand(&net, &o, &d, &demand, &p).unwrap();
    check_limit(&t);
    for (trip, load) in [
        ("ab1", 10.0),
        ("ab2", 5.0),
        ("bc1", 10.0),
        ("bc2", 10.0),
        ("bc3", 3.0),
    ] {
        assert_eq!(trip_loads(&t, trip), [(1, load)], "{trip}");
    }
    assert_eq!(stop_refused(&t, "A"), (5.0, 5.0));
    assert_eq!(stop_refused(&t, "B"), (11.0, 11.0));
    let tr = t.trips.as_ref().unwrap();
    let refused: Vec<(&str, f64, f64)> = (0..tr.load.len())
        .filter(|&k| tr.denied_boardings.as_ref().unwrap()[k] > 0.0)
        .map(|k| {
            (
                tr.trip_id[k].as_str(),
                tr.denied_boardings.as_ref().unwrap()[k],
                tr.denied_travellers.as_ref().unwrap()[k],
            )
        })
        .collect();
    assert_eq!(
        refused,
        [("ab1", 5.0, 5.0), ("bc1", 8.0, 8.0), ("bc2", 3.0, 3.0)]
    );
    // two patterns, one row of the routes
    assert_eq!(t.segments.denied_boardings.as_ref().unwrap(), &[5.0, 11.0]);
    assert_eq!(t.segments.denied_travellers.as_ref().unwrap(), &[5.0, 11.0]);
    assert_eq!(t.routes.denied_boardings.as_ref().unwrap(), &[16.0]);
    assert_eq!(t.routes.denied_travellers.as_ref().unwrap(), &[13.0]);
    let pr = &t.pairs;
    assert_eq!(pr.denied.as_ref().unwrap(), &[13.0, 0.0]);
    assert_eq!(pr.not_served.as_ref().unwrap(), &[0.0, 0.0]);
    let at_stops: f64 = t.stops.denied_travellers.as_ref().unwrap().iter().sum();
    assert_eq!(at_stops, 13.0 + 3.0);
    brute(&net, &o, &d, &demand, &p).check(&net, &t);
}

/// A frequency-based route with fixed times (`exact_times`), a vehicle
/// leaving A every 10 minutes from 08:00 for C: as on a timetable, 25 who
/// want 08:10 leave 15 behind, 08:20 takes 10 of them and 08:30 the last 5.
/// The row of the period has 20 refusals of 15 travellers.
#[test]
fn a_traveller_refused_by_two_vehicles_of_a_period() {
    let net = feed(
        &[("F", Some(0), vec![("f", vec![("A", 0), ("C", 10 * M)])])],
        Some(
            "trip_id,start_time,end_time,headway_secs,exact_times\n\
             f,08:00:00,09:00:00,600,1\n",
        ),
    );
    let (o, d) = points();
    let demand = [(0, 0, 25.0)];
    let p = params(VehicleCapacity::Uniform(10.0));
    let t = assign_demand(&net, &o, &d, &demand, &p).unwrap();
    check_limit(&t);
    assert_eq!(trip_loads(&t, "f"), [(1, 25.0)]);
    assert_eq!(stop_refused(&t, "A"), (20.0, 15.0));
    let tr = t.trips.as_ref().unwrap();
    assert_eq!(tr.frequency_start, [Some(T8)]);
    assert_eq!(tr.denied_boardings.as_ref().unwrap(), &[20.0]);
    assert_eq!(tr.denied_travellers.as_ref().unwrap(), &[15.0]);
    // three vehicles of the period carry passengers: 08:10, 08:20, 08:30
    assert_eq!(tr.capacity.as_ref().unwrap(), &[Some(30.0)]);
    assert_eq!(t.segments.denied_travellers.as_ref().unwrap(), &[15.0]);
    assert_eq!(t.routes.denied_travellers.as_ref().unwrap(), &[15.0]);
    assert_eq!(t.pairs.denied.as_ref().unwrap(), &[15.0]);
    assert_eq!(t.pairs.not_served.as_ref().unwrap(), &[0.0]);
    brute(&net, &o, &d, &demand, &p).check(&net, &t);
}

/// The tables without the columns of the limit.
fn without_limit(t: &DemandAssignment) -> DemandAssignment {
    let mut t = t.clone();
    t.segments.denied_boardings = None;
    t.stops.denied_boardings = None;
    t.routes.denied_boardings = None;
    t.segments.denied_travellers = None;
    t.stops.denied_travellers = None;
    t.routes.denied_travellers = None;
    t.pairs.denied = None;
    t.pairs.not_served = None;
    t.pairs.extra_time = None;
    if let Some(tr) = &mut t.trips {
        tr.denied_boardings = None;
        tr.denied_travellers = None;
    }
    t
}

/// Passengers on board keep their places; at a stop the room left goes to
/// those who reached it first, and those who reached it at the same time
/// share it in proportion.
#[test]
fn those_on_board_keep_their_places_and_the_first_to_come_board_first() {
    let net = feed(
        &[(
            "L",
            Some(0),
            vec![
                (
                    "l1",
                    vec![("A", T8 + 10 * M), ("B", T8 + 15 * M), ("C", T8 + 20 * M)],
                ),
                (
                    "l2",
                    vec![("A", T8 + 30 * M), ("B", T8 + 35 * M), ("C", T8 + 40 * M)],
                ),
            ],
        )],
        None,
    );
    let (o, d) = points();
    let p = params(VehicleCapacity::Uniform(10.0));

    // 8 from A, on board at B, where 6 who have waited since 08:01 want to
    // board: 2 fit
    let demand = [(0, 0, 8.0), (1, 0, 6.0)];
    let t = assign_demand(&net, &o, &d, &demand, &p).unwrap();
    check_limit(&t);
    assert_eq!(trip_loads(&t, "l1"), [(1, 8.0), (2, 10.0)]);
    assert_eq!(trip_loads(&t, "l2"), [(2, 4.0)]);
    assert_eq!(stop_denied(&t, "B"), 4.0);
    assert_eq!(stop_denied(&t, "A"), 0.0);
    let pr = &t.pairs;
    assert_eq!(pr.denied.as_ref().unwrap(), &[0.0, 4.0]);
    assert_eq!(pr.not_served.as_ref().unwrap(), &[0.0, 0.0]);
    let extra = pr.extra_time.as_ref().unwrap();
    assert_eq!(extra[0], Some(0.0));
    assert!(close(extra[1].unwrap(), 4.0 * 20.0 / 6.0));

    // two origins near B: the nearer reaches B first and boards first
    let demand = [(0, 0, 8.0), (1, 0, 1.5), (2, 0, 3.0)];
    let free = {
        let mut f = p.clone();
        f.capacity_limit = false;
        assign_demand(&net, &o, &d, &demand, &f).unwrap()
    };
    // both take l1 at B without the limit
    assert_eq!(trip_loads(&free, "l1"), [(1, 8.0), (2, 12.5)]);
    let t = assign_demand(&net, &o, &d, &demand, &p).unwrap();
    check_limit(&t);
    assert_eq!(trip_loads(&t, "l1"), [(1, 8.0), (2, 10.0)]);
    assert_eq!(trip_loads(&t, "l2"), [(2, 2.5)]);
    assert_eq!(t.pairs.denied.as_ref().unwrap(), &[0.0, 0.0, 2.5]);

    // the same origin to two destinations: the same time at the stop, the
    // room shared in proportion (2 of 2 + 6)
    let demand = [(0, 0, 8.0), (1, 0, 2.0), (1, 1, 6.0)];
    let t = assign_demand(&net, &o, &d, &demand, &p).unwrap();
    check_limit(&t);
    assert_eq!(trip_loads(&t, "l1"), [(1, 8.0), (2, 10.0)]);
    let den = t.pairs.denied.as_ref().unwrap();
    assert!(close(den[1], 1.5) && close(den[2], 4.5), "{den:?}");
}

/// The excess of a full vehicle takes a parallel line when that is the
/// next best, and a line without a capacity has no limit.
#[test]
fn a_parallel_line_takes_the_excess() {
    let net = feed(
        &[
            (
                "L",
                Some(0),
                vec![
                    ("l1", vec![("A", T8 + 10 * M), ("C", T8 + 20 * M)]),
                    ("l2", vec![("A", T8 + 40 * M), ("C", T8 + 50 * M)]),
                ],
            ),
            (
                "P",
                Some(0),
                vec![("p1", vec![("A", T8 + 12 * M), ("C", T8 + 26 * M)])],
            ),
        ],
        None,
    );
    let (o, d) = points();
    let demand = [(0, 0, 25.0)];
    let p = params(VehicleCapacity::Rules(vec![route("L", 10.0)]));
    let t = assign_demand(&net, &o, &d, &demand, &p).unwrap();
    check_limit(&t);
    assert_eq!(trip_loads(&t, "l1"), [(1, 10.0)]);
    assert_eq!(trip_loads(&t, "p1"), [(1, 15.0)]);
    assert_eq!(trip_loads(&t, "l2"), []);
    let pr = &t.pairs;
    assert_eq!(pr.denied.as_ref().unwrap(), &[15.0]);
    assert_eq!(pr.not_served.as_ref().unwrap(), &[0.0]);
    assert!(close(
        pr.extra_time.as_ref().unwrap()[0].unwrap(),
        15.0 * 6.0 / 25.0
    ));
    // P has no capacity: no load factor where it runs
    let tr = t.trips.as_ref().unwrap();
    let k = tr.trip_id.iter().position(|x| x == "p1").unwrap();
    assert_eq!(tr.capacity.as_ref().unwrap()[k], None);
    // the threads change nothing
    let mut q = p.clone();
    for n in [2, 8] {
        q.n_threads = n;
        let u = assign_demand(&net, &o, &d, &demand, &q).unwrap();
        assert_eq!(format!("{u:?}"), format!("{t:?}"));
    }
}

/// The refusals: the limit without a capacity, with the method
/// frequency_share and worked out in parts.
#[test]
fn the_limit_is_refused_where_it_does_not_apply() {
    let net = hand();
    let (o, d) = hand_points();
    let demand = [(0, 0, 1.0)];
    let mut p = hand_params();
    p.capacity_limit = true;
    let e = assign_demand(&net, &o, &d, &demand, &p).unwrap_err();
    assert!(e.to_string().contains("capacity_limit"), "{e}");
    p.capacity = Some(VehicleCapacity::Uniform(10.0));
    p.method = AssignMethod::FrequencyShare;
    let e = assign_demand(&net, &o, &d, &demand, &p).unwrap_err();
    assert!(e.to_string().contains("frequency_share"), "{e}");
    p.method = AssignMethod::Shortest;
    assert!(assign_demand(&net, &o, &d, &demand, &p).is_ok());
    let e = crate::unstable::assign_demand_part(&net, &o, &d, &demand, &p, 0, 1).unwrap_err();
    assert!(e.to_string().contains("in parts"), "{e}");
    let e = crate::unstable::assign_demand_merge(&net, &o, &d, &demand, &p, &[]).unwrap_err();
    assert!(e.to_string().contains("in parts"), "{e}");
}

/// A frequency-based route with two periods (every 10 minutes to 08:30,
/// then every 20): the vehicles are one per headway, none carries more
/// than its capacity, and those left behind ride later vehicles, of the
/// second period too.
#[test]
fn a_frequency_route_with_two_periods() {
    let net = feed(
        &[(
            "F",
            Some(0),
            vec![("f", vec![("A", 0), ("B", 5 * M), ("C", 10 * M)])],
        )],
        Some(
            "trip_id,start_time,end_time,headway_secs\n\
             f,08:00:00,08:30:00,600\n\
             f,08:30:00,09:30:00,1200\n",
        ),
    );
    let (o, d) = points();
    let mut p = params(VehicleCapacity::Uniform(10.0));
    p.time_window = 20;
    let demand = [(0, 0, 60.0), (1, 0, 20.0)];
    let t = assign_demand(&net, &o, &d, &demand, &p).unwrap();
    check_limit(&t);
    let den: f64 = t.pairs.denied.as_ref().unwrap().iter().sum();
    assert!(den > 10.0, "{den}");
    let tr = t.trips.as_ref().unwrap();
    let starts: Vec<Option<i32>> = tr.frequency_start.clone();
    assert!(starts.contains(&Some(T8)) && starts.contains(&Some(T8 + 30 * M)));
    // the slots: the brute force follows each vehicle
    let b = brute(&net, &o, &d, &demand, &p);
    b.check(&net, &t);
    for (v, loads) in &b.vehicles {
        for l in loads {
            assert!(*l <= 10.0 * (1.0 + 1e-12), "{v:?} {loads:?}");
        }
    }
    let mut q = p.clone();
    q.n_threads = 4;
    assert_eq!(
        format!("{:?}", assign_demand(&net, &o, &d, &demand, &q).unwrap()),
        format!("{t:?}")
    );
}

/// Lines that share stops, transfers, a frequency-based route with two
/// periods and small vehicles: the engine and the brute force agree on
/// every load, refusal and pair.
#[test]
fn the_brute_force_agrees_on_a_web_of_lines() {
    let trips = |prefix: &str, deps: &[i32], calls: &[(&'static str, i32)]| {
        deps.iter()
            .enumerate()
            .map(|(k, &d)| {
                let id: &'static str = Box::leak(format!("{prefix}{k}").into_boxed_str());
                (id, calls.iter().map(|&(s, t)| (s, T8 + d + t)).collect())
            })
            .collect::<Vec<_>>()
    };
    let m = |x: i32| x * M;
    let net = feed(
        &[
            (
                "R1",
                Some(0),
                trips(
                    "a",
                    &[m(5), m(15) + 7, m(25) + 3, m(35) + 11, m(45) + 2],
                    &[("A", 0), ("B", m(5) + 13), ("C", m(11) + 2)],
                ),
            ),
            (
                "RX",
                None,
                trips("x", &[m(13) + 1, m(37) + 5], &[("A", 0), ("C", m(7) + 31)]),
            ),
            (
                "R2",
                Some(1),
                trips(
                    "b",
                    &[m(17) + 4, m(29) + 9, m(44) + 6, m(58) + 1],
                    &[("B", 0), ("C", m(5) + 7), ("D", m(15) + 19)],
                ),
            ),
            (
                "F",
                Some(0),
                vec![("f", vec![("A", 0), ("B", m(6) + 5), ("C", m(12) + 17)])],
            ),
        ],
        Some(
            "trip_id,start_time,end_time,headway_secs\n\
             f,08:00:00,08:30:00,420\n\
             f,08:30:00,09:30:00,660\n",
        ),
    );
    let o = vec![at(1.2, 1.3), at(1.3, 4.8), at(1.0, 4.0), at(0.8, 1.1)];
    let d = vec![at(1.2, 8.8), at(8.8, 9.2), at(1.4, 9.2), at(9.1, 8.7)];
    let demand = [
        (0, 0, 31.0),
        (0, 1, 17.5),
        (1, 0, 22.25),
        (1, 1, 9.0),
        (2, 3, 13.0),
        (3, 2, 19.5),
        (3, 3, 7.75),
        (2, 0, 11.0),
    ];
    let mut p = params(VehicleCapacity::Rules(vec![
        route("R1", 6.0),
        route("RX", 4.0),
        route("R2", 5.0),
        route("F", 3.0),
    ]));
    p.time_window = 15;
    p.max_trip_duration = 70;
    let t = assign_demand(&net, &o, &d, &demand, &p).unwrap();
    check_limit(&t);
    let den: f64 = t.stops.denied_boardings.as_ref().unwrap().iter().sum();
    let ns: f64 = t.pairs.not_served.as_ref().unwrap().iter().sum();
    let transfers: f64 = t.stops.transfers_in.iter().sum();
    eprintln!("web: refused {den}, not served {ns}, transfers {transfers}");
    assert!(den > 20.0 && ns > 0.0 && transfers > 0.0);
    let b = brute(&net, &o, &d, &demand, &p);
    b.check(&net, &t);
    eprintln!(
        "web: {} routings again, {} with trips equally good",
        b.routings,
        TIES.with(|t| t.get())
    );
    assert!(b.routings > 2 * TIES.with(|t| t.get()));
    for (v, loads) in &b.vehicles {
        let c = match net.layer().patterns[v.0 as usize].route_id.as_str() {
            "R1" => 6.0,
            "RX" => 4.0,
            "R2" => 5.0,
            _ => 3.0,
        };
        assert!(
            loads.iter().all(|&l| l <= c * (1.0 + 1e-12)),
            "{v:?} {loads:?}"
        );
    }
    // the threads change nothing
    let mut q = p.clone();
    q.n_threads = 3;
    let u = assign_demand(&net, &o, &d, &demand, &q).unwrap();
    assert_eq!(format!("{u:?}"), format!("{t:?}"));
    // with one ride at most and with more room
    for (rides, c) in [(1, 6.0), (2, 2.5), (3, 11.0)] {
        let mut q = p.clone();
        q.max_rides = rides;
        q.capacity = Some(VehicleCapacity::Uniform(c));
        let t = assign_demand(&net, &o, &d, &demand, &q).unwrap();
        check_limit(&t);
        brute(&net, &o, &d, &demand, &q).check(&net, &t);
    }
}

/// The sample networks: the sums hold with a capacity that binds, the
/// threads change nothing, and a capacity no vehicle fills gives the
/// tables without the limit.
fn check_sample(net: &Network, pts: &[(f64, f64)], demand: &[(u32, u32, f64)], window: i32) {
    let mut p = sample_params(window);
    p.by_trip = true;
    p.n_threads = 1;
    p.capacity = Some(VehicleCapacity::Uniform(4.0));
    let plain = assign_demand(net, pts, pts, demand, &p).unwrap();
    p.capacity_limit = true;
    let t = assign_demand(net, pts, pts, demand, &p).unwrap();
    check_limit(&t);
    let den: f64 = t.stops.denied_boardings.as_ref().unwrap().iter().sum();
    let ns: f64 = t.pairs.not_served.as_ref().unwrap().iter().sum();
    let before = plain
        .segments
        .load_factor
        .as_ref()
        .unwrap()
        .iter()
        .flatten()
        .fold(0.0f64, |a, &b| a.max(b));
    eprintln!("refused {den}, not served {ns}, largest load factor without the limit {before}");
    assert!(den > 0.0 && before > 1.0);
    for threads in [2, 8] {
        p.n_threads = threads;
        let u = assign_demand(net, pts, pts, demand, &p).unwrap();
        assert_eq!(format!("{u:?}"), format!("{t:?}"), "{threads} threads");
    }
    // room for all
    // room for all: a capacity far above any load, and the largest load
    // of a row of the trips (no vehicle carries more: a row of a frequency
    // period is all its vehicles), which never binds; the tables are those
    // without the limit, the capacities of frequency periods included
    let tr = plain.trips.as_ref().unwrap();
    let largest = tr.load.iter().fold(0.0f64, |a, &b| a.max(b));
    assert!(largest > 4.0, "{largest}");
    for c in [1e9, largest] {
        p.capacity_limit = true;
        p.capacity = Some(VehicleCapacity::Uniform(c));
        let big = assign_demand(net, pts, pts, demand, &p).unwrap();
        p.capacity_limit = false;
        let free = assign_demand(net, pts, pts, demand, &p).unwrap();
        assert_eq!(format!("{:?}", without_limit(&big)), format!("{free:?}"));
        let zeros = |v: &Option<Vec<f64>>| v.as_ref().unwrap().iter().all(|&x| x == 0.0);
        assert!(zeros(&big.stops.denied_boardings) && zeros(&big.pairs.not_served));
        assert!(zeros(&big.stops.denied_travellers));
        let lf = free.segments.load_factor.as_ref().unwrap();
        let top = lf.iter().flatten().fold(0.0f64, |a, &b| a.max(b));
        eprintln!("capacity {c}: largest load factor {top}");
    }
}

#[test]
fn the_sums_hold_with_the_limit_on_the_sample_with_timetables() {
    let Some(dir) = crate::sample_data::poa() else {
        return;
    };
    let net = crate::build_from_dir(&dir, &Default::default()).unwrap();
    let pts = poa_points(40);
    let demand = random_demand(pts.len() as u32, 0.3, 5);
    check_sample(&net, &pts, &demand, 15);
}

#[test]
fn the_sums_hold_with_the_limit_on_the_sample_with_frequencies() {
    let Some(dir) = crate::sample_data::spo() else {
        return;
    };
    let net = crate::build_from_dir(dir, &Default::default()).unwrap();
    let pts = spo_points(dir);
    let pts = &pts[..pts.len().min(60)];
    let demand = random_demand(pts.len() as u32, 0.3, 5);
    check_sample(&net, pts, &demand, 12);
}

// ---------------------------------------------------------------------
// The brute force: the same rule, followed group by group, with loads
// added up again from every ride at every step, the next departure found
// by looking at every group, and a router that tries every sequence of
// vehicles.

type Veh = (u32, u32, u32, i64);

#[derive(Clone, Debug)]
struct Piece {
    row: u32,
    w: f64,
    departure: i32,
    total: i32,
    access: i32,
    done: Vec<limit::LegV>,
    plan: Vec<limit::LegV>,
    egress: i32,
    ready: i32,
    denied: bool,
    forbidden: Vec<Veh>,
    /// Where it was refused.
    places: Vec<BPlace>,
    /// `None` riding, `Some(Some(arrival))` arrived, `Some(None)` not served.
    end: Option<Option<i32>>,
}

/// A place where a traveller is refused, for the brute force: a stop, a
/// pattern at a position, a route (`route_id`, direction of the pattern), a
/// trip (pattern, trip, period) at a position.
#[derive(Clone, Debug, PartialEq)]
enum BPlace {
    Stop(u32),
    Segment(u32, u32),
    Route(String, Option<u8>),
    Trip((u32, u32, u32), u32),
}

struct BruteOut {
    /// Per vehicle, the load of each segment.
    vehicles: BTreeMap<Veh, Vec<f64>>,
    /// Per (pattern, trip, period), per segment.
    trip_loads: BTreeMap<(u32, u32, u32), Vec<f64>>,
    trip_denied: BTreeMap<(u32, u32, u32), Vec<f64>>,
    /// The travellers refused, each once per place.
    travellers: Vec<(BPlace, f64)>,
    /// Per demand row: denied, not served, served, sum of extra seconds.
    pairs: Vec<[f64; 4]>,
    /// The groups routed again.
    routings: usize,
}

fn veh_of(layer: &TransitLayer, l: &limit::LegV) -> Veh {
    let tr = l.trip;
    if tr.period == NO_PERIOD {
        return (tr.pattern, tr.trip, NO_PERIOD, 0);
    }
    let trip = &layer.patterns[tr.pattern as usize].trips[tr.trip as usize];
    let f = &trip.frequencies[tr.period as usize];
    let start = l.board_time - trip.departures[tr.board_pos as usize];
    (
        tr.pattern,
        tr.trip,
        tr.period,
        (i64::from(start) - i64::from(f.start)).div_euclid(i64::from(f.headway)),
    )
}

fn key_of(layer: &TransitLayer, l: &limit::LegV) -> (i32, Veh, u32) {
    let tr = l.trip;
    let time = if tr.period == NO_PERIOD {
        let trip = &layer.patterns[tr.pattern as usize].trips[tr.trip as usize];
        *trip.departures[..=tr.board_pos as usize]
            .iter()
            .max()
            .unwrap()
    } else {
        l.board_time
    };
    (time, veh_of(layer, l), tr.board_pos)
}

/// Every way from `stop` reached at `time` to the stops of `egress`, with
/// at most `rides` vehicles, none `forbidden`: the earliest arrival before
/// `deadline`, then the fewest vehicles, then the first stop of `egress`.
/// `(arrival, legs, seconds after the last ride or after `time`)`.
#[allow(clippy::too_many_arguments)]
fn brute_route(
    layer: &TransitLayer,
    p: &AssignParams,
    inp: &LimitInputs,
    stop: u32,
    time: i32,
    rides: usize,
    forbidden: &[Veh],
    egress: &[(u32, i32)],
    deadline: i32,
) -> Option<(i32, Vec<limit::LegV>, i32)> {
    let active = layer.active_services(p.date, crate::transit::matrix::weekday(p.date));
    let max_mm = inp.walk_mms * p.max_walk_time * 60;
    let walks = |s: u32| -> Vec<(u32, i32)> {
        inp.transfers[s as usize]
            .iter()
            .filter(|&&(_, mm)| mm < max_mm)
            .map(|&(t, mm)| (t, mm / inp.walk_mms))
            .collect()
    };
    let egress_at = |s: u32| egress.iter().position(|&(x, _)| x == s);
    // the best (arrival, rides, order) and every trip that has it: (legs,
    // egress)
    type Trips = Vec<(Vec<limit::LegV>, i32)>;
    let mut best: Option<((i32, usize, usize), Trips)> = None;
    let mut consider = |c: (i32, usize, usize, Vec<limit::LegV>, i32)| {
        if c.0 >= deadline {
            return;
        }
        let k = (c.0, c.1, c.2);
        match &mut best {
            Some((b, _)) if *b < k => {}
            Some((b, list)) if *b == k => {
                if !list.contains(&(c.3.clone(), c.4)) {
                    list.push((c.3, c.4));
                }
            }
            _ => best = Some((k, vec![(c.3, c.4)])),
        }
    };
    // walking from where it is
    let mut starts = vec![(stop, time, 0)];
    for (t, s) in walks(stop) {
        starts.push((t, time + s, s));
    }
    for &(s, at, walked) in &starts {
        if let Some(k) = egress_at(s) {
            let e = egress[k].1;
            consider((at + e, 0, k, Vec::new(), walked + e));
        }
    }
    // (stop, ready, walk before, legs)
    let mut queue: Vec<(u32, i32, i32, Vec<limit::LegV>)> = starts
        .iter()
        .map(|&(s, at, w)| (s, at, w, Vec::new()))
        .collect();
    while let Some((s, ready, walked, legs)) = queue.pop() {
        if legs.len() >= rides {
            continue;
        }
        for (pi, pat) in layer.patterns.iter().enumerate() {
            let allowed = crate::transit::raptor::route_type_mode(pat.route_type)
                .flatten()
                .is_some_and(|m| p.transit_modes.contains(&m));
            if !allowed {
                continue;
            }
            for i in 0..pat.stops.len() {
                if pat.stops[i] != s || !pat.pickups[i] {
                    continue;
                }
                let earliest = ready + 60;
                // every vehicle that can be boarded there
                let mut boards: Vec<(u32, u32, i32)> = Vec::new();
                for (ti, trip) in pat.trips.iter().enumerate() {
                    if !active[trip.service as usize] {
                        continue;
                    }
                    let dep = trip.departures[i];
                    if trip.frequencies.is_empty() {
                        if dep > earliest {
                            boards.push((ti as u32, NO_PERIOD, dep));
                        }
                        continue;
                    }
                    for (e, f) in trip.frequencies.iter().enumerate() {
                        // the expected boarding and the vehicles after it
                        let Some(mut b) = crate::options::search::frequency_board(f, dep, earliest)
                        else {
                            continue;
                        };
                        loop {
                            let start = b - dep;
                            let ok = if f.exact {
                                start < f.end
                            } else {
                                start <= f.end
                            };
                            if !ok {
                                break;
                            }
                            boards.push((ti as u32, e as u32, b));
                            b += f.headway;
                        }
                    }
                }
                for (ti, period, b) in boards {
                    let trip = &pat.trips[ti as usize];
                    for j in i + 1..pat.stops.len() {
                        if !pat.dropoffs[j] {
                            continue;
                        }
                        let arr = if period == NO_PERIOD {
                            trip.arrivals[j]
                        } else {
                            b + trip.arrivals[j] - trip.departures[i]
                        };
                        let leg = limit::LegV {
                            trip: TripRide {
                                pattern: pi as u32,
                                trip: ti,
                                period,
                                board_pos: i as u32,
                                alight_pos: j as u32,
                            },
                            board_time: b,
                            ride_time: arr - b,
                            transfer: walked,
                        };
                        if forbidden.contains(&veh_of(layer, &leg)) || arr >= deadline {
                            continue;
                        }
                        // a later vehicle of a frequency period that is not
                        // the first one allowed: the router boards the
                        // first one not forbidden
                        if period != NO_PERIOD {
                            let f = &trip.frequencies[period as usize];
                            let first = crate::options::search::frequency_board(
                                f,
                                trip.departures[i],
                                earliest,
                            )
                            .unwrap();
                            let mut x = first;
                            let mut skip = false;
                            while x < b {
                                let l2 = limit::LegV {
                                    board_time: x,
                                    ..leg
                                };
                                if !forbidden.contains(&veh_of(layer, &l2)) {
                                    skip = true;
                                    break;
                                }
                                x += f.headway;
                            }
                            if skip {
                                continue;
                            }
                        }
                        let mut l2 = legs.clone();
                        l2.push(leg);
                        let q = pat.stops[j];
                        if let Some(k) = egress_at(q) {
                            let e = egress[k].1;
                            consider((arr + e, l2.len(), k, l2.clone(), e));
                        }
                        queue.push((q, arr, 0, l2.clone()));
                        for (t, w) in walks(q) {
                            queue.push((t, arr + w, w, l2.clone()));
                        }
                    }
                }
            }
        }
    }
    let (k, list) = best?;
    if list.len() == 1 {
        let (legs, e) = list.into_iter().next().unwrap();
        return Some((k.0, legs, e));
    }
    // trips equally good: the engine's choice, which must be one of them
    let mine = limit::route_again(
        layer,
        &inp.transfers,
        p,
        inp.walk_mms,
        stop,
        time,
        rides,
        forbidden,
        egress,
        deadline,
    )
    .expect("the engine finds a trip");
    assert_eq!(mine.0, k.0);
    assert!(
        list.contains(&(mine.1.clone(), mine.2)),
        "the engine's trip {mine:?} is not one of the best {list:?}"
    );
    TIES.with(|t| t.set(t.get() + 1));
    Some(mine)
}

thread_local! {
    /// The routings with trips equally good, decided by the engine.
    static TIES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn brute(
    net: &Network,
    o: &[(f64, f64)],
    d: &[(f64, f64)],
    demand: &[(u32, u32, f64)],
    p: &AssignParams,
) -> BruteOut {
    let (layer, data) = net.transit_parts().unwrap();
    let inp = limit_inputs(net.street(), layer, data, o, d, demand, p).unwrap();
    let cap = |pat: u32, trip: u32| -> Option<f64> {
        let pt = &layer.patterns[pat as usize];
        match p.capacity.as_ref().unwrap() {
            VehicleCapacity::Uniform(c) => Some(*c),
            VehicleCapacity::Rules(rules) => rules.iter().find_map(|r| match r {
                CapacityRule::Route {
                    route_id,
                    direction_id,
                    capacity,
                } if *route_id == pt.route_id
                    && (direction_id.is_none()
                        || *direction_id == pt.trips[trip as usize].direction_id) =>
                {
                    Some(*capacity)
                }
                _ => None,
            }),
        }
    };
    let tw = p.time_window as f64;
    let mut pieces: Vec<Piece> = inp
        .travellers
        .iter()
        .map(|t| Piece {
            row: t.row,
            w: demand[t.row as usize].2 / tw,
            departure: t.departure,
            total: t.total,
            access: t.access,
            done: Vec::new(),
            plan: t.legs.clone(),
            egress: t.egress,
            ready: t.departure + t.access + t.legs[0].transfer,
            denied: false,
            forbidden: Vec::new(),
            places: Vec::new(),
            end: None,
        })
        .collect();
    let mut travellers: Vec<(BPlace, f64)> = Vec::new();
    let max_t = p.max_trip_duration * 60;
    let mut trip_denied: BTreeMap<(u32, u32, u32), Vec<f64>> = BTreeMap::new();
    let mut routings = 0;
    loop {
        let next = pieces
            .iter()
            .filter(|x| x.end.is_none())
            .map(|x| key_of(layer, &x.plan[0]))
            .min();
        let Some(key) = next else { break };
        let (time, veh, pos) = key;
        let pat = &layer.patterns[veh.0 as usize];
        let stop = pat.stops[pos as usize];
        let mut here: Vec<usize> = (0..pieces.len())
            .filter(|&k| pieces[k].end.is_none() && key_of(layer, &pieces[k].plan[0]) == key)
            .collect();
        here.sort_by_key(|&k| (pieces[k].ready, k));
        // the load of the vehicle from every ride made
        let n_seg = pat.stops.len() - 1;
        let mut load = vec![0.0; n_seg];
        for x in &pieces {
            for l in &x.done {
                if veh_of(layer, l) == veh {
                    for v in &mut load[l.trip.board_pos as usize..l.trip.alight_pos as usize] {
                        *v += x.w;
                    }
                }
            }
        }
        let c = cap(veh.0, veh.1);
        let mut k = 0;
        let mut left: Vec<usize> = Vec::new();
        while k < here.len() {
            let ready = pieces[here[k]].ready;
            let class: Vec<usize> = here[k..]
                .iter()
                .copied()
                .take_while(|&g| pieces[g].ready == ready)
                .collect();
            k += class.len();
            let f = match c {
                None => 1.0,
                Some(c) => {
                    let want: Vec<f64> = (0..n_seg)
                        .map(|s| {
                            class
                                .iter()
                                .filter(|&&g| {
                                    let tr = pieces[g].plan[0].trip;
                                    (tr.board_pos as usize..tr.alight_pos as usize).contains(&s)
                                })
                                .map(|&g| pieces[g].w)
                                .sum()
                        })
                        .collect();
                    limit::share_that_fits(c, &load, &want)
                }
            };
            for g in class {
                let w = pieces[g].w;
                let a = if f >= 1.0 { w } else { w * f };
                let dn = w - a;
                let tr = pieces[g].plan[0].trip;
                if a > 0.0 {
                    for v in &mut load[tr.board_pos as usize..tr.alight_pos as usize] {
                        *v += a;
                    }
                }
                if dn > 0.0 {
                    trip_denied
                        .entry((veh.0, veh.1, veh.2))
                        .or_insert_with(|| vec![0.0; n_seg])[pos as usize] += dn;
                    let mut copy = pieces[g].clone();
                    copy.w = dn;
                    pieces[g].w = a;
                    copy.denied = true;
                    if !copy.forbidden.contains(&veh) {
                        copy.forbidden.push(veh);
                    }
                    let mut dirs = pat.trips.iter().map(|x| x.direction_id);
                    let first = dirs.next().flatten();
                    let dir = if dirs.all(|x| x == first) {
                        first
                    } else {
                        None
                    };
                    for place in [
                        BPlace::Stop(stop),
                        BPlace::Segment(veh.0, pos),
                        BPlace::Route(pat.route_id.clone(), dir),
                        BPlace::Trip((veh.0, veh.1, veh.2), pos),
                    ] {
                        if !copy.places.contains(&place) {
                            copy.places.push(place.clone());
                            match travellers.iter_mut().find(|(x, _)| *x == place) {
                                Some(e) => e.1 += dn,
                                None => travellers.push((place, dn)),
                            }
                        }
                    }
                    pieces.push(copy);
                    left.push(pieces.len() - 1);
                }
                if a > 0.0 {
                    let x = &mut pieces[g];
                    let leg = x.plan.remove(0);
                    x.done.push(leg);
                    let alight = leg.board_time + leg.ride_time;
                    if x.plan.is_empty() {
                        x.end = Some(Some(alight + x.egress));
                    } else {
                        x.ready = alight + x.plan[0].transfer;
                    }
                } else {
                    // all of it refused: the copy goes on
                    pieces[g].end = Some(None);
                    pieces[g].w = 0.0;
                }
            }
        }
        for g in left {
            routings += 1;
            let x = pieces[g].clone();
            let rides = p.max_rides - x.done.len();
            let found = brute_route(
                layer,
                p,
                &inp,
                stop,
                time,
                rides,
                &x.forbidden,
                &inp.egress[x.row as usize],
                x.departure + max_t,
            );
            let y = &mut pieces[g];
            match found {
                None => y.end = Some(None),
                Some((arrival, legs, egress)) => {
                    y.egress = egress;
                    if legs.is_empty() {
                        y.plan.clear();
                        y.end = Some(Some(arrival));
                    } else {
                        let first = legs[0];
                        let b = layer.patterns[first.trip.pattern as usize].stops
                            [first.trip.board_pos as usize];
                        if !(b == stop && first.transfer == 0) {
                            y.ready = time + first.transfer;
                        }
                        y.plan = legs;
                    }
                }
            }
        }
    }
    let mut out = BruteOut {
        vehicles: BTreeMap::new(),
        trip_loads: BTreeMap::new(),
        trip_denied,
        travellers,
        pairs: vec![[0.0; 4]; demand.len()],
        routings,
    };
    for x in &pieces {
        if x.w == 0.0 {
            continue;
        }
        for l in &x.done {
            let v = veh_of(layer, l);
            let n = layer.patterns[v.0 as usize].stops.len() - 1;
            for s in l.trip.board_pos..l.trip.alight_pos {
                out.vehicles.entry(v).or_insert_with(|| vec![0.0; n])[s as usize] += x.w;
                out.trip_loads
                    .entry((v.0, v.1, v.2))
                    .or_insert_with(|| vec![0.0; n])[s as usize] += x.w;
            }
        }
        let r = &mut out.pairs[x.row as usize];
        if x.denied {
            r[0] += x.w;
        }
        match x.end {
            Some(None) => r[1] += x.w,
            Some(Some(a)) => {
                r[2] += x.w;
                r[3] += x.w * f64::from(a - x.departure - x.total);
            }
            None => unreachable!(),
        }
        let _ = x.access;
    }
    out
}

impl BruteOut {
    /// The engine's tables against the brute force: the load and the
    /// boardings refused of every trip (period) and segment, and the
    /// refused, not served and extra minutes of every pair.
    fn check(&self, net: &Network, t: &DemandAssignment) {
        let layer = net.layer();
        type Key = (u32, String, Option<i32>, u32);
        let name = |p: u32, ti: u32, period: u32| -> (String, Option<i32>) {
            let trip = &layer.patterns[p as usize].trips[ti as usize];
            let start = (period != NO_PERIOD).then(|| trip.frequencies[period as usize].start);
            (trip.trip_id.clone(), start)
        };
        let mut mine: BTreeMap<Key, (f64, f64)> = BTreeMap::new();
        for (which, map) in [(0, &self.trip_loads), (1, &self.trip_denied)] {
            for (&(p, ti, period), v) in map {
                let (id, start) = name(p, ti, period);
                for (s, &x) in v.iter().enumerate() {
                    if x > 0.0 {
                        let e = mine
                            .entry((p, id.clone(), start, s as u32 + 1))
                            .or_insert((0.0, 0.0));
                        if which == 0 {
                            e.0 += x;
                        } else {
                            e.1 += x;
                        }
                    }
                }
            }
        }
        let tr = t.trips.as_ref().unwrap();
        let den = tr.denied_boardings.as_ref().unwrap();
        let mut theirs: BTreeMap<Key, (f64, f64)> = BTreeMap::new();
        for k in 0..tr.load.len() {
            theirs.insert(
                (
                    tr.pattern[k],
                    tr.trip_id[k].clone(),
                    tr.frequency_start[k],
                    tr.stop_sequence[k],
                ),
                (tr.load[k], den[k]),
            );
        }
        assert_eq!(
            mine.keys().collect::<Vec<_>>(),
            theirs.keys().collect::<Vec<_>>()
        );
        for (k, a) in &mine {
            let b = theirs[k];
            assert!(
                close(a.0, b.0) && close(a.1, b.1),
                "{k:?}: brute {a:?}, engine {b:?}"
            );
        }
        // the travellers refused, once per place
        let mut want: Vec<(BPlace, f64)> = self.travellers.clone();
        want.retain(|(_, w)| *w > 0.0);
        let mut got: Vec<(BPlace, f64)> = Vec::new();
        let st = &t.stops;
        for k in 0..st.stop_id.len() {
            let s = layer
                .stop_ids
                .iter()
                .position(|x| *x == st.stop_id[k])
                .unwrap();
            got.push((
                BPlace::Stop(s as u32),
                st.denied_travellers.as_ref().unwrap()[k],
            ));
        }
        let sg = &t.segments;
        for k in 0..sg.load.len() {
            got.push((
                BPlace::Segment(sg.pattern[k], sg.stop_sequence[k] - 1),
                sg.denied_travellers.as_ref().unwrap()[k],
            ));
        }
        let rt = &t.routes;
        for k in 0..rt.route_id.len() {
            got.push((
                BPlace::Route(rt.route_id[k].clone(), rt.direction_id[k]),
                rt.denied_travellers.as_ref().unwrap()[k],
            ));
        }
        for k in 0..tr.load.len() {
            let p = tr.pattern[k];
            let pat = &layer.patterns[p as usize];
            let ti = pat
                .trips
                .iter()
                .position(|x| x.trip_id == tr.trip_id[k])
                .unwrap();
            let period = match tr.frequency_start[k] {
                None => NO_PERIOD,
                Some(s) => pat.trips[ti]
                    .frequencies
                    .iter()
                    .position(|f| f.start == s)
                    .unwrap() as u32,
            };
            got.push((
                BPlace::Trip((p, ti as u32, period), tr.stop_sequence[k] - 1),
                tr.denied_travellers.as_ref().unwrap()[k],
            ));
        }
        got.retain(|(_, w)| *w > 0.0);
        assert_eq!(got.len(), want.len(), "brute {want:?}, engine {got:?}");
        for (place, w) in &want {
            let g = got
                .iter()
                .find(|(x, _)| x == place)
                .unwrap_or_else(|| panic!("{place:?} not in {got:?}"));
            assert!(close(g.1, *w), "{place:?}: brute {w}, engine {}", g.1);
        }
        let pr = &t.pairs;
        for (r, b) in self.pairs.iter().enumerate() {
            assert!(
                close(pr.denied.as_ref().unwrap()[r], b[0]),
                "row {r} denied"
            );
            assert!(
                close(pr.not_served.as_ref().unwrap()[r], b[1]),
                "row {r} not served"
            );
            if b[0] > 0.0 {
                let extra = (b[2] > 0.0).then(|| b[3] / b[2] / 60.0);
                assert!(
                    close_opt(pr.extra_time.as_ref().unwrap()[r], extra),
                    "row {r} extra {:?} {extra:?}",
                    pr.extra_time.as_ref().unwrap()[r]
                );
            }
        }
    }
}
