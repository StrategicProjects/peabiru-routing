//! The load against the capacity of the vehicles (`AssignParams::capacity`):
//! on hand-made feeds where the vehicles that carry each load are known,
//! the rules of the table (direction, route, mode), the refusals, and the
//! sums that have to hold on the sample networks.

use super::*;
use crate::{apply_transit_scenario, CapacityRule, HeadwayPeriod, StretchTimes};
use crate::{TransitMode, TransitModification, VehicleCapacity};

fn route(id: &str, direction_id: Option<u8>, capacity: f64) -> CapacityRule {
    CapacityRule::Route {
        route_id: id.into(),
        direction_id,
        capacity,
    }
}

fn mode(mode: TransitMode, capacity: f64) -> CapacityRule {
    CapacityRule::Mode { mode, capacity }
}

/// The tables without the columns of the capacity.
fn without_capacity(t: &DemandAssignment) -> DemandAssignment {
    let mut t = t.clone();
    t.segments.capacity = None;
    t.segments.load_factor = None;
    t.routes.max_load_factor = None;
    t.routes.max_load_factor_from_stop_id = None;
    t.routes.max_load_factor_to_stop_id = None;
    if let Some(tr) = &mut t.trips {
        tr.capacity = None;
        tr.load_factor = None;
    }
    t
}

/// The capacity columns: as long as their tables, `load_factor` the load
/// over the capacity, both missing together, and `max_load_factor` of the
/// routes the largest of the load factors of their stop pairs.
fn check_columns(t: &DemandAssignment) {
    let s = &t.segments;
    let (cap, lf) = (
        s.capacity.as_ref().unwrap(),
        s.load_factor.as_ref().unwrap(),
    );
    assert_eq!(cap.len(), s.load.len());
    assert_eq!(lf.len(), s.load.len());
    for k in 0..s.load.len() {
        match (cap[k], lf[k]) {
            (Some(c), Some(f)) => {
                assert!(c > 0.0);
                assert_eq!(f, s.load[k] / c);
                assert!(close(f * c, s.load[k]));
            }
            (None, None) => {}
            other => panic!("{other:?}"),
        }
    }
    if let Some(tr) = &t.trips {
        let (cap, lf) = (
            tr.capacity.as_ref().unwrap(),
            tr.load_factor.as_ref().unwrap(),
        );
        assert_eq!(cap.len(), tr.load.len());
        for k in 0..tr.load.len() {
            assert_eq!(lf[k], cap[k].map(|c| tr.load[k] / c));
        }
    }
    let r = &t.routes;
    let n = r.route_id.len();
    let f = r.max_load_factor.as_ref().unwrap();
    let from = r.max_load_factor_from_stop_id.as_ref().unwrap();
    let to = r.max_load_factor_to_stop_id.as_ref().unwrap();
    assert_eq!((f.len(), from.len(), to.len()), (n, n, n));
    for k in 0..n {
        assert_eq!(f[k].is_some(), from[k].is_some());
        assert_eq!(f[k].is_some(), to[k].is_some());
    }
}

/// `(capacity, load_factor)` of the segment of a route between two stops.
fn segment(t: &DemandAssignment, route: &str, from: &str, to: &str) -> (Option<f64>, f64) {
    let s = &t.segments;
    let k = (0..s.load.len())
        .find(|&k| {
            s.route_id[k] == route
                && s.from_stop_id[k] == format!("hand:{from}")
                && s.to_stop_id[k] == format!("hand:{to}")
        })
        .unwrap_or_else(|| panic!("{route} {from}-{to} in {s:?}"));
    (s.capacity.as_ref().unwrap()[k], s.load[k])
}

/// The capacity of the rows of the table of trips of a trip, by position.
fn trip_capacity(t: &DemandAssignment, trip: &str) -> Vec<(u32, Option<i32>, Option<f64>)> {
    let tr = t.trips.as_ref().unwrap();
    (0..tr.load.len())
        .filter(|&k| tr.trip_id[k] == trip)
        .map(|k| {
            (
                tr.stop_sequence[k],
                tr.frequency_start[k],
                tr.capacity.as_ref().unwrap()[k],
            )
        })
        .collect()
}

/// On the hand-made feed, over 40 minutes from 08:00, the vehicles of R1
/// (a1 at 08:10 and a2 at 08:30), RX (x1 at 08:24) and R2 (b1 and b2,
/// leaving B at 08:27 and 08:47) all carry passengers (see
/// `the_passengers_on_each_vehicle_of_the_hand_made_feed`): each segment
/// offers the capacity of the vehicles of its route that ride it.
#[test]
fn the_capacity_of_the_vehicles_of_the_hand_made_feed() {
    let net = hand();
    let (o, d) = hand_points();
    let mut p = hand_params();
    p.time_window = 40;
    p.by_trip = true;
    let demand = [(0, 0, 40.0), (1, 1, 8.0), (1, 2, 3.0)];
    let plain = assign_demand(&net, &o, &d, &demand, &p).unwrap();
    assert!(plain.segments.capacity.is_none() && plain.routes.max_load_factor.is_none());
    assert!(plain.trips.as_ref().unwrap().capacity.is_none());

    // R1 50 for both directions, R2 30 in its direction (1) and 99 in the
    // other, which it does not run; RX has none
    p.capacity = Some(VehicleCapacity::Rules(vec![
        route("R1", None, 50.0),
        route("R2", Some(1), 30.0),
        route("R2", Some(0), 99.0),
    ]));
    let t = assign_demand(&net, &o, &d, &demand, &p).unwrap();
    assert_eq!(
        format!("{:?}", without_capacity(&t)),
        format!("{plain:?}"),
        "the capacity changes no load"
    );
    check_columns(&t);
    for (r, a, b, c) in [
        ("R1", "A", "B", 100.0),
        ("R1", "B", "C", 100.0),
        ("R2", "B", "C", 60.0),
        ("R2", "C", "D", 60.0),
    ] {
        let (cap, load) = segment(&t, r, a, b);
        assert_eq!(cap, Some(c), "{r} {a}-{b}");
        assert!(load > 0.0);
    }
    assert_eq!(segment(&t, "RX", "A", "C").0, None);
    assert_eq!(
        trip_capacity(&t, "a1"),
        [(1, None, Some(50.0)), (2, None, Some(50.0))]
    );
    assert_eq!(trip_capacity(&t, "b2")[0], (1, None, Some(30.0)));
    assert_eq!(trip_capacity(&t, "x1"), [(1, None, None)]);
    // the routes: R1 by its fuller segment, RX without
    let r = &t.routes;
    let row = |id: &str| r.route_id.iter().position(|x| x == id).unwrap();
    let f = r.max_load_factor.as_ref().unwrap();
    let (ab, bc) = (segment(&t, "R1", "A", "B").1, segment(&t, "R1", "B", "C").1);
    let k = row("R1");
    assert_eq!(f[k], Some(ab.max(bc) / 100.0));
    let at = if ab >= bc { "hand:A" } else { "hand:B" };
    assert_eq!(
        r.max_load_factor_from_stop_id.as_ref().unwrap()[k].as_deref(),
        Some(at)
    );
    assert_eq!(f[row("RX")], None);
    assert_eq!(
        r.max_load_factor_from_stop_id.as_ref().unwrap()[row("RX")],
        None
    );

    // a rule of a direction wins over one of the route, which wins over
    // one of the mode: R1 runs direction 0 (40), R2 keeps 30, RX takes the
    // 70 of the buses
    p.capacity = Some(VehicleCapacity::Rules(vec![
        mode(TransitMode::Bus, 70.0),
        route("R1", None, 50.0),
        route("R1", Some(0), 40.0),
        route("R2", None, 30.0),
        mode(TransitMode::Subway, 1200.0),
    ]));
    let t = assign_demand(&net, &o, &d, &demand, &p).unwrap();
    check_columns(&t);
    assert_eq!(segment(&t, "R1", "A", "B").0, Some(80.0));
    assert_eq!(segment(&t, "R2", "C", "D").0, Some(60.0));
    assert_eq!(segment(&t, "RX", "A", "C").0, Some(70.0));
    assert_eq!(trip_capacity(&t, "x1"), [(1, None, Some(70.0))]);

    // one number for every route; twice the capacity, half the factors
    p.capacity = Some(VehicleCapacity::Uniform(25.0));
    let one = assign_demand(&net, &o, &d, &demand, &p).unwrap();
    check_columns(&one);
    assert_eq!(segment(&one, "R1", "A", "B").0, Some(50.0));
    assert_eq!(segment(&one, "RX", "A", "C").0, Some(25.0));
    p.capacity = Some(VehicleCapacity::Uniform(50.0));
    let two = assign_demand(&net, &o, &d, &demand, &p).unwrap();
    let half = |v: &Option<Vec<Option<f64>>>| -> Vec<Option<f64>> {
        v.as_ref()
            .unwrap()
            .iter()
            .map(|x| x.map(|x| x / 2.0))
            .collect()
    };
    assert_eq!(
        two.segments.load_factor.clone().unwrap(),
        half(&one.segments.load_factor)
    );
    assert_eq!(
        two.routes.max_load_factor.clone().unwrap(),
        half(&one.routes.max_load_factor)
    );

    // the same without the table of trips, on many threads and in parts
    for by_trip in [false, true] {
        p.by_trip = by_trip;
        p.n_threads = 1;
        let whole = assign_demand(&net, &o, &d, &demand, &p).unwrap();
        assert_eq!(whole.segments, two.segments);
        assert_eq!(whole.routes, two.routes);
        assert_eq!(whole.trips.is_some(), by_trip);
        p.n_threads = 8;
        let many = assign_demand(&net, &o, &d, &demand, &p).unwrap();
        assert_eq!(format!("{many:?}"), format!("{whole:?}"));
        check_parts(&net, &o, &d, &demand, &p, &whole);
    }

    // frequency_share: the departures of the window (08:00 to 08:40) from
    // the first stop of each line: R1 two, RX one, R2 one (08:27)
    let mut f = p.clone();
    f.method = AssignMethod::FrequencyShare;
    f.by_trip = false;
    f.capacity = Some(VehicleCapacity::Uniform(10.0));
    let t = assign_demand(&net, &o, &d, &demand, &f).unwrap();
    check_columns(&t);
    let s = &t.segments;
    for k in 0..s.load.len() {
        let want = match s.route_id[k].as_str() {
            "R1" => 20.0,
            "RX" | "R2" => 10.0,
            other => panic!("{other}"),
        };
        assert_eq!(s.capacity.as_ref().unwrap()[k], Some(want), "{s:?}");
    }
    let mut none = f.clone();
    none.capacity = None;
    let plain = assign_demand(&net, &o, &d, &demand, &none).unwrap();
    assert_eq!(format!("{:?}", without_capacity(&t)), format!("{plain:?}"));
    check_parts(&net, &o, &d, &demand, &f, &t);
}

/// `RF` runs A-C every 10 minutes until 08:10 and every 5 minutes from
/// then on, without fixed times. By timetable, the passengers of the
/// first minutes board vehicles of the first period at their expected
/// times, 5 minutes after they are ready, the others vehicles of the
/// second; the capacity of each period is that of its vehicles from the
/// first to the last boarded, a whole number of them counted one per
/// headway from the start of the period (a passenger who boards at an
/// expected time is on the vehicle of the headway it falls in), and the
/// segment has both. By strategies, the
/// window (08:00 to 08:20) has one departure of the first period and two
/// of the second.
#[test]
fn a_frequency_trip_with_two_periods() {
    let net = grid_network(
        "route_id,agency_id,route_short_name,route_long_name,route_type\nRF,AG,F,Freq,3\n",
        "route_id,service_id,trip_id,direction_id\nRF,WK,f1,0\n",
        "trip_id,arrival_time,departure_time,stop_id,stop_sequence\n\
f1,00:00:00,00:00:00,A,1\nf1,00:06:00,00:06:00,C,2\n",
        Some(
            "trip_id,start_time,end_time,headway_secs\n\
f1,06:00:00,08:10:00,600\nf1,08:10:00,12:00:00,300\n",
        ),
    );
    let (o, d) = hand_points();
    let mut p = hand_params();
    p.by_trip = true;
    p.capacity = Some(VehicleCapacity::Uniform(60.0));
    let demand = [(0, 0, 20.0)];
    let t = assign_demand(&net, &o, &d, &demand, &p).unwrap();
    check_columns(&t);
    check_trips(&net, &t);
    // ready at r = 08:00 + 60 m + w_a + 60: the first period boards at
    // r + 300 while that is not after 08:10, the second at max(r, 08:10)
    // + 150
    let (_, dd) = hand_points();
    let walk = {
        let trace = choices(&net, &o, &dd, &[(0, 0, 1.0)], &p);
        trace
            .iter()
            .find_map(|(_, _, c)| match c {
                MinuteChoice::Transit { access, .. } => Some(*access),
                _ => None,
            })
            .unwrap()
    };
    let ready = |m: i32| 8 * H + 60 * m + walk + 60;
    let first: Vec<i32> = (0..20)
        .map(ready)
        .filter(|r| r + 300 <= 8 * H + 10 * M)
        .map(|r| r + 300)
        .collect();
    let second: Vec<i32> = (0..20)
        .map(ready)
        .filter(|r| r + 300 > 8 * H + 10 * M)
        .map(|r| r.max(8 * H + 10 * M) + 150)
        .collect();
    assert!(!first.is_empty() && !second.is_empty());
    // the template leaves A at 0: a boarding at b is on vehicle
    // (b - period start) / headway, rounded down
    let vehicles = |b: &[i32], start: i32, h: i32| {
        let slot = |x: i32| (x - start).div_euclid(h);
        f64::from(slot(b[b.len() - 1]) - slot(b[0]) + 1)
    };
    let (v1, v2) = (
        vehicles(&first, 6 * H, 600),
        vehicles(&second, 8 * H + 10 * M, 300),
    );
    // as many as the boardings span, and no more than one more
    let span = |b: &[i32], h: i32| f64::from(b[b.len() - 1] - b[0]) / f64::from(h) + 1.0;
    for (v, s) in [(v1, span(&first, 600)), (v2, span(&second, 300))] {
        assert!(
            v.fract() == 0.0 && v >= s.floor() && v <= s.ceil() + 1.0,
            "{v} {s}"
        );
    }
    eprintln!(
        "vehicles {v1} {v2} for boardings that span {} {}",
        span(&first, 600),
        span(&second, 300)
    );
    assert_eq!(
        trip_capacity(&t, "f1"),
        [
            (1, Some(6 * H), Some(60.0 * v1)),
            (1, Some(8 * H + 10 * M), Some(60.0 * v2)),
        ]
    );
    assert_eq!(
        t.segments.capacity.as_ref().unwrap(),
        &[Some(60.0 * (v1 + v2))]
    );
    check_parts(&net, &o, &d, &demand, &p, &t);
    p.by_trip = false;
    let no_trips = assign_demand(&net, &o, &d, &demand, &p).unwrap();
    assert_eq!(no_trips.segments, t.segments);
    check_parts(&net, &o, &d, &demand, &p, &no_trips);

    let mut f = p.clone();
    f.method = AssignMethod::FrequencyShare;
    let t = assign_demand(&net, &o, &d, &demand, &f).unwrap();
    check_columns(&t);
    assert_eq!(t.segments.capacity.as_ref().unwrap(), &[Some(60.0 * 3.0)]);
    assert_eq!(
        t.segments.load_factor.as_ref().unwrap(),
        &[Some(20.0 / 180.0)]
    );
}

/// The counting rule of the method shortest, on loads made up: the trips
/// of the timetable that leave a stop between the first and the last with
/// passengers count, those without passengers included; a frequency
/// period counts its vehicles from the first to the last boarded.
#[test]
fn the_vehicles_between_the_first_and_the_last_with_passengers() {
    let mut times = String::from("trip_id,arrival_time,departure_time,stop_id,stop_sequence\n");
    let mut trips = String::from("route_id,service_id,trip_id,direction_id\n");
    for (k, dep) in [10, 20, 30, 40].into_iter().enumerate() {
        let dep = 8 * H + dep * M;
        trips += &format!("R1,WK,t{k},0\n");
        for (i, (s, t)) in [("A", dep), ("B", dep + 5 * M), ("C", dep + 10 * M)]
            .iter()
            .enumerate()
        {
            times += &format!("t{k},{},{},{s},{}\n", hms(*t), hms(*t), i + 1);
        }
    }
    let net = grid_network(
        "route_id,agency_id,route_short_name,route_long_name,route_type\nR1,AG,1,One,3\n",
        &trips,
        &times,
        None,
    );
    let (layer, _) = net.transit_parts().unwrap();
    let mut p = hand_params();
    p.capacity = Some(VehicleCapacity::Uniform(10.0));
    let tp = p.transit();
    let setup = capacity::Setup::new(layer, &p, &tp).unwrap().unwrap();
    // t0 and t2 carry passengers from A to B, t2 alone from B to C
    let mut load = capacity::TripMap::new();
    load.insert((0, 0, NO_PERIOD), vec![5.0, 0.0]);
    load.insert((0, 2, NO_PERIOD), vec![2.0, 3.0]);
    let spans = capacity::TripMap::new();
    assert_eq!(
        setup.segments(layer, 0, &[7.0, 3.0], Some(&load), Some(&spans)),
        [Some(30.0), Some(10.0)]
    );
    assert_eq!(
        setup.segments(layer, 0, &[7.0, 0.0], Some(&load), Some(&spans)),
        [Some(30.0), None]
    );
    assert_eq!(
        setup.trip_row(layer, (0, 2, NO_PERIOD), 1, Some(&spans)),
        Some(10.0)
    );

    // a frequency period boarded by vehicles that start from 08:00 to
    // 08:15, every 5 minutes: four vehicles
    let net = grid_network(
        "route_id,agency_id,route_short_name,route_long_name,route_type\nRF,AG,F,Freq,3\n",
        "route_id,service_id,trip_id,direction_id\nRF,WK,f1,0\n",
        "trip_id,arrival_time,departure_time,stop_id,stop_sequence\n\
f1,00:00:00,00:00:00,A,1\nf1,00:06:00,00:06:00,C,2\n",
        Some("trip_id,start_time,end_time,headway_secs\nf1,06:00:00,12:00:00,300\n"),
    );
    let (layer, _) = net.transit_parts().unwrap();
    let setup = capacity::Setup::new(layer, &p, &tp).unwrap().unwrap();
    let mut load = capacity::TripMap::new();
    load.insert((0, 0, 0), vec![9.0]);
    let mut spans = capacity::TripMap::new();
    spans.insert((0, 0, 0), vec![(8 * H, 8 * H + 15 * M)]);
    assert_eq!(
        setup.segments(layer, 0, &[9.0], Some(&load), Some(&spans)),
        [Some(40.0)]
    );
    assert_eq!(
        setup.trip_row(layer, (0, 0, 0), 0, Some(&spans)),
        Some(40.0)
    );
    // starts from 08:01 to 08:14 (expected times): 08:01 is 361 minutes
    // into the period, in the headway of the vehicle of 08:00 (361 / 5
    // rounded down), 08:14 in that of 08:10: three vehicles, where the
    // count by the span would be 13 / 5 + 1 = 3.6; 08:04 to 08:06 are on
    // the vehicles of 08:00 and 08:05
    for (span, want) in [
        ((8 * H + M, 8 * H + 14 * M), 30.0),
        ((8 * H + 4 * M, 8 * H + 6 * M), 20.0),
        ((8 * H + 4 * M, 8 * H + 4 * M), 10.0),
    ] {
        spans.insert((0, 0, 0), vec![span]);
        assert_eq!(
            setup.segments(layer, 0, &[9.0], Some(&load), Some(&spans)),
            [Some(want)],
            "{span:?}"
        );
        assert_eq!(
            setup.trip_row(layer, (0, 0, 0), 0, Some(&spans)),
            Some(want)
        );
    }
}

/// A scenario network takes the capacities of its routes by `route_id`,
/// those it adds included.
#[test]
fn the_capacity_of_the_routes_of_a_scenario() {
    let net = hand();
    let new = TransitModification::add_route(
        "RN",
        ["hand:A", "hand:B"],
        [HeadwayPeriod::new(8 * H, 9 * H, 4 * M)],
        StretchTimes::Times(vec![3 * M]),
    );
    let scen = apply_transit_scenario(&net, &[new]).unwrap();
    let (o, d) = hand_points();
    let mut p = hand_params();
    p.time_window = 40;
    p.by_trip = true;
    p.capacity = Some(VehicleCapacity::Rules(vec![
        route("RN", None, 12.0),
        route("R1", None, 50.0),
    ]));
    let demand = [(0, 0, 40.0), (0, 2, 10.0), (1, 1, 8.0)];
    let t = assign_demand(&scen, &o, &d, &demand, &p).unwrap();
    check_columns(&t);
    let s = &t.segments;
    let k = (0..s.load.len())
        .find(|&k| s.route_id[k] == "RN")
        .expect("the new route carries passengers");
    let c = s.capacity.as_ref().unwrap()[k].unwrap();
    assert!(c >= 12.0, "{c}");
    let tr = t.trips.as_ref().unwrap();
    let rows: Vec<usize> = (0..tr.load.len())
        .filter(|&k| tr.route_id[k] == "RN")
        .collect();
    assert!(!rows.is_empty());
    let sum: f64 = rows
        .iter()
        .map(|&k| tr.capacity.as_ref().unwrap()[k].unwrap())
        .sum();
    assert!(close(sum, c), "{sum} {c}");
    // the route is not in the network the scenario was applied to
    match assign_demand(&net, &o, &d, &demand, &p) {
        Err(RouteError::Invalid(m)) => assert!(m.contains("'RN'"), "{m}"),
        other => panic!("{other:?}"),
    }
    check_parts(&scen, &o, &d, &demand, &p, &t);
}

#[test]
fn capacities_that_cannot_be_read_are_refused() {
    let net = hand();
    let (o, d) = hand_points();
    for method in [AssignMethod::Shortest, AssignMethod::FrequencyShare] {
        let err = |c: VehicleCapacity| {
            let mut p = hand_params();
            p.method = method;
            p.capacity = Some(c);
            let one = match assign_demand(&net, &o, &d, &[(0, 0, 1.0)], &p) {
                Err(RouteError::Invalid(m)) => m,
                other => panic!("{other:?}"),
            };
            // the parts refuse it too
            assert!(
                crate::unstable::assign_demand_part(&net, &o, &d, &[(0, 0, 1.0)], &p, 0, 1)
                    .is_err()
            );
            one
        };
        for v in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            assert!(err(VehicleCapacity::Uniform(v)).contains("positive"), "{v}");
            let m = err(VehicleCapacity::Rules(vec![route("R1", None, v)]));
            assert!(m.contains("row 1") && m.contains("positive"), "{m}");
            let m = err(VehicleCapacity::Rules(vec![mode(TransitMode::Bus, v)]));
            assert!(m.contains("positive"), "{m}");
        }
        let m = err(VehicleCapacity::Rules(vec![
            route("R1", None, 5.0),
            route("R9", None, 5.0),
        ]));
        assert!(m.contains("row 2") && m.contains("'R9'"), "{m}");
        let m = err(VehicleCapacity::Rules(vec![
            route("R1", Some(0), 5.0),
            route("R1", None, 6.0),
            route("R1", Some(0), 7.0),
        ]));
        assert!(m.contains("row 3") && m.contains("more than once"), "{m}");
        let m = err(VehicleCapacity::Rules(vec![
            route("R1", None, 5.0),
            route("R1", None, 6.0),
        ]));
        assert!(m.contains("more than once"), "{m}");
        let m = err(VehicleCapacity::Rules(vec![
            mode(TransitMode::Bus, 5.0),
            mode(TransitMode::Bus, 6.0),
        ]));
        assert!(m.contains("BUS") && m.contains("more than once"), "{m}");
        let m = err(VehicleCapacity::Rules(vec![route("R1", Some(2), 5.0)]));
        assert!(m.contains("direction_id"), "{m}");
        assert!(err(VehicleCapacity::Rules(vec![])).contains("no rows"));
    }
}

/// The capacity on a sample network: it changes no load, the load factor
/// is the load over it, it does not depend on the threads or the parts,
/// twice the capacity halves every factor, and with one capacity `c` it
/// is `c` times a whole number of vehicles of the timetable (method
/// shortest on a network without frequencies) or `c` times the departures
/// of the window counted from `transit_patterns()` (method
/// frequency_share).
fn check_sample(
    net: &Network,
    pts: &[(f64, f64)],
    demand: &[(u32, u32, f64)],
    method: AssignMethod,
) {
    let mut p = sample_params(15);
    p.method = method;
    p.n_threads = 0;
    let plain = assign_demand(net, pts, pts, demand, &p).unwrap();
    let c = 80.0;
    p.capacity = Some(VehicleCapacity::Uniform(c));
    let t = assign_demand(net, pts, pts, demand, &p).unwrap();
    assert_eq!(format!("{:?}", without_capacity(&t)), format!("{plain:?}"));
    check_columns(&t);
    let caps = t.segments.capacity.clone().unwrap();
    assert!(caps.iter().all(Option::is_some));
    p.n_threads = 1;
    let one = assign_demand(net, pts, pts, demand, &p).unwrap();
    assert_eq!(format!("{one:?}"), format!("{t:?}"));
    p.n_threads = 0;
    check_parts(net, pts, pts, demand, &p, &t);
    p.capacity = Some(VehicleCapacity::Uniform(2.0 * c));
    let two = assign_demand(net, pts, pts, demand, &p).unwrap();
    let lf = |t: &DemandAssignment| t.segments.load_factor.clone().unwrap();
    let halves: Vec<Option<f64>> = lf(&t).iter().map(|x| x.map(|x| x / 2.0)).collect();
    assert_eq!(lf(&two), halves);
    p.capacity = Some(VehicleCapacity::Uniform(c));

    let pat = transit_patterns(net, true).unwrap();
    let st = pat.stop_times.as_ref().unwrap();
    let (layer, _) = net.transit_parts().unwrap();
    let active = layer.active_services(DATE, crate::transit::matrix::weekday(DATE));
    let running = |pattern: u32, trip_id: &str| {
        let pt = &layer.patterns[pattern as usize];
        let trip = pt.trips.iter().find(|t| t.trip_id == trip_id).unwrap();
        active[trip.service as usize]
    };
    let s = &t.segments;
    match method {
        AssignMethod::Shortest => {
            assert!(!net.layer().has_frequencies);
            p.by_trip = true;
            let tr = assign_demand(net, pts, pts, demand, &p).unwrap();
            check_columns(&tr);
            let rows = tr.trips.as_ref().unwrap();
            assert!(rows
                .capacity
                .as_ref()
                .unwrap()
                .iter()
                .all(|&x| x == Some(c)));
            // the departures of the loaded trips from the first stop of
            // each segment, and all the departures of the pattern there
            let mut loaded: BTreeMap<(u32, u32), (i32, i32)> = BTreeMap::new();
            for k in 0..rows.load.len() {
                let e = loaded
                    .entry((rows.pattern[k], rows.stop_sequence[k]))
                    .or_insert((i32::MAX, i32::MIN));
                e.0 = e.0.min(rows.departure[k]);
                e.1 = e.1.max(rows.departure[k]);
            }
            let mut all: BTreeMap<(u32, u32), Vec<i32>> = BTreeMap::new();
            for k in 0..st.departure.len() {
                if running(st.pattern[k], &st.trip_id[k]) {
                    all.entry((st.pattern[k], st.stop_sequence[k]))
                        .or_default()
                        .push(st.departure[k]);
                }
            }
            let mut empty = 0;
            for k in 0..s.load.len() {
                let key = (s.pattern[k], s.stop_sequence[k]);
                let (a, b) = loaded[&key];
                let n = all[&key].iter().filter(|&&x| a <= x && x <= b).count();
                let with_load = (0..rows.load.len())
                    .filter(|&j| (rows.pattern[j], rows.stop_sequence[j]) == key)
                    .count();
                empty += n - with_load;
                assert_eq!(caps[k], Some(c * n as f64), "{key:?}");
            }
            eprintln!(
                "{} segments, {} rows of trips, {empty} vehicles without passengers counted",
                s.load.len(),
                rows.load.len()
            );
        }
        AssignMethod::FrequencyShare => {
            let (lo, hi) = (14 * H, 14 * H + 15 * 60);
            let mut first: HashMap<(u32, &str), i32> = HashMap::new();
            for k in 0..st.departure.len() {
                if st.stop_sequence[k] == 1 {
                    first.insert((st.pattern[k], st.trip_id[k].as_str()), st.departure[k]);
                }
            }
            let mut departures: BTreeMap<u32, f64> = BTreeMap::new();
            let f = &pat.frequencies;
            for k in 0..f.start.len() {
                if !running(f.pattern[k], &f.trip_id[k]) {
                    continue;
                }
                let dep = first[&(f.pattern[k], f.trip_id[k].as_str())];
                let a = (f.start[k] + dep).max(lo);
                let b = (f.end[k] + dep).min(hi);
                *departures.entry(f.pattern[k]).or_insert(0.0) +=
                    f64::from((b - a).max(0)) / f64::from(f.headway[k]);
            }
            for k in 0..pat.trips.trip_id.len() {
                let pt = pat.trips.pattern[k];
                if !pat.trips.frequency[k]
                    && running(pt, &pat.trips.trip_id[k])
                    && (lo..hi).contains(&pat.trips.first_departure[k])
                {
                    *departures.entry(pt).or_insert(0.0) += 1.0;
                }
            }
            for k in 0..s.load.len() {
                let want = c * departures[&s.pattern[k]];
                let got = caps[k].unwrap();
                assert!(close(got, want), "pattern {}: {got} {want}", s.pattern[k]);
            }
        }
    }
}

#[test]
fn the_capacity_on_the_sample_with_frequencies() {
    let Some(dir) = crate::sample_data::spo() else {
        return;
    };
    let net = crate::build_from_dir(dir, &Default::default()).unwrap();
    let pts = spo_points(dir);
    let pts = &pts[..pts.len().min(60)];
    let demand = random_demand(pts.len() as u32, 0.3, 5);
    check_sample(&net, pts, &demand, AssignMethod::FrequencyShare);
    // by timetable on frequency-based trips: the capacity of the rows of
    // the trips added up is that of the segments, every period having its
    // own vehicles
    let mut p = sample_params(15);
    p.by_trip = true;
    p.capacity = Some(VehicleCapacity::Uniform(80.0));
    let t = assign_demand(&net, pts, pts, &demand, &p).unwrap();
    check_columns(&t);
    let tr = t.trips.as_ref().unwrap();
    let mut sums: BTreeMap<(u32, u32), f64> = BTreeMap::new();
    for k in 0..tr.load.len() {
        let c = tr.capacity.as_ref().unwrap()[k].unwrap();
        assert!(c >= 80.0 - 1e-9, "at least one vehicle: {c}");
        *sums
            .entry((tr.pattern[k], tr.stop_sequence[k]))
            .or_insert(0.0) += c;
    }
    let s = &t.segments;
    for k in 0..s.load.len() {
        let want = sums[&(s.pattern[k], s.stop_sequence[k])];
        assert!(close(s.capacity.as_ref().unwrap()[k].unwrap(), want));
    }
    let mut plain = p.clone();
    plain.capacity = None;
    let without = assign_demand(&net, pts, pts, &demand, &plain).unwrap();
    assert_eq!(
        format!("{:?}", without_capacity(&t)),
        format!("{without:?}")
    );
    check_parts(&net, pts, pts, &demand, &p, &t);
}

#[test]
fn the_capacity_on_the_sample_with_timetables() {
    let Some(dir) = crate::sample_data::poa() else {
        return;
    };
    let net = crate::build_from_dir(&dir, &Default::default()).unwrap();
    let pts = poa_points(40);
    let demand = random_demand(pts.len() as u32, 0.3, 5);
    check_sample(&net, &pts, &demand, AssignMethod::Shortest);
    check_sample(&net, &pts, &demand, AssignMethod::FrequencyShare);
}
