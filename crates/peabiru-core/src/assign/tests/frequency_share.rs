//! The assignment by strategies (`AssignMethod::FrequencyShare`) on
//! hand-made feeds, where every number is known, against the assignment by
//! timetable where the two have to agree, and the sums that have to hold
//! on the sample networks. The strategies themselves are checked against
//! brute force in `assign/strategy/tests.rs`.

use super::*;

fn fs_params() -> AssignParams {
    let mut p = hand_params();
    p.method = AssignMethod::FrequencyShare;
    p.time_window = 60;
    p
}

const ROUTES: &str = "route_id,agency_id,route_short_name,route_long_name,route_type\n\
R1,AG,1,One,3\nR2,AG,2,Two,3\n";

/// Two routes by timetable, regular in the window from 08:00 to 09:00.
/// `R1` runs A-B-C in 5 + 5 minutes every 10 minutes (08:00 to 08:50 and,
/// outside the window, 09:00 to 09:50). `R2`, with `two`, runs B-C-D in
/// 7 + 10 minutes every 20 minutes (08:05, 08:25, 08:45 and 09:05 to
/// 09:45): it shares B-C with `R1`.
fn regular(two: bool) -> Network {
    let mut times = String::from("trip_id,arrival_time,departure_time,stop_id,stop_sequence\n");
    let mut trips = String::from("route_id,service_id,trip_id,direction_id\n");
    let mut trip = |route: &str, id: String, calls: &[(&str, i32)]| {
        trips += &format!("{route},WK,{id},0\n");
        for (k, (s, t)) in calls.iter().enumerate() {
            times += &format!("{id},{},{},{s},{}\n", hms(*t), hms(*t), k + 1);
        }
    };
    for k in 0..12 {
        let dep = 8 * H + k * 10 * M;
        trip(
            "R1",
            format!("a{k}"),
            &[("A", dep), ("B", dep + 5 * M), ("C", dep + 10 * M)],
        );
    }
    if two {
        for k in 0..6 {
            let dep = 8 * H + 5 * M + k * 20 * M;
            trip(
                "R2",
                format!("b{k}"),
                &[("B", dep), ("C", dep + 7 * M), ("D", dep + 17 * M)],
            );
        }
    }
    grid_network(ROUTES, &trips, &times, None)
}

/// The walks of the hand-made points, in seconds: origin 0 to A, origin
/// 1 to B, C to destination 0 and D to destination 1, as the assignment
/// by timetable times them.
fn hand_walks(net: &Network) -> [f64; 4] {
    let (o, d) = hand_points();
    let mut p = hand_params();
    p.time_window = 60;
    let demand = [(0, 0, 1.0), (0, 1, 1.0), (1, 1, 1.0)];
    let trace = choices(net, &o, &d, &demand, &p);
    let ends = |row: u32| {
        trace
            .iter()
            .find_map(|(r, _, c)| match c {
                MinuteChoice::Transit { access, egress, .. } if *r == row => {
                    Some((f64::from(*access), f64::from(*egress)))
                }
                _ => None,
            })
            .unwrap()
    };
    let (w_a, w_c) = ends(0);
    let (_, w_d) = ends(1);
    let (w_b, _) = ends(2);
    [w_a, w_b, w_c, w_d]
}

fn row(t: &DemandAssignment, route: &str, sequence: u32) -> Option<usize> {
    (0..t.segments.load.len())
        .find(|&k| t.segments.route_id[k] == route && t.segments.stop_sequence[k] == sequence)
}

fn stop_row(t: &DemandAssignment, id: &str) -> usize {
    let id = format!("hand:{id}");
    t.stops.stop_id.iter().position(|s| *s == id).unwrap()
}

/// Every number of the tables on the two regular routes.
///
/// The lines: `R1` with 6 departures in the hour (a headway of 600 s) and
/// `R2` with 3 (1200 s). Expected seconds from each stop, by hand, from
/// the destinations backwards (60 s at every boarding, then half the
/// combined headway):
///
/// - to near C (egress `c`). From B: `R1` (300 from its departure) and
///   `R2` (420). `R1` alone 60 + 300 + 300 = 660; `R2` is attractive
///   (420 + 60 < 660): together one vehicle every 400 s, 60 + 200 +
///   (2 x 300 + 420) / 3 = 600. From A: `R1` alone, staying on at B:
///   60 + 300 + 600 = 960.
/// - to near D (egress `d`). From C: `R2`, 60 + 600 + 600 = 1260. From B:
///   `R2` (1020 from its departure) alone 60 + 600 + 1020 = 1680; `R1` to
///   C and `R2` there is 300 + 1260 = 1560 from its departure, attractive
///   (1560 + 60 < 1680): together 60 + 200 + (2 x 1560 + 1020) / 3 = 1640.
///   From A: `R1`, where staying on at B (300 + 1260) beats alighting
///   there (1640): 60 + 300 + 300 + 1560 = 2220.
#[test]
fn the_tables_of_two_regular_routes() {
    let net = regular(true);
    let (o, d) = hand_points();
    let [w_a, w_b, w_c, w_d] = hand_walks(&net);
    let p = fs_params();
    // near A to near C, near A to near D, near B to near D, near B to
    // near C, near B to a block away, near A to the corner, no trips
    let demand = [
        (0, 0, 40.0),
        (0, 1, 10.0),
        (1, 1, 7.5),
        (1, 0, 6.0),
        (1, 2, 3.0),
        (0, 3, 5.0),
        (0, 2, 0.0),
    ];
    let t = assign_demand(&net, &o, &d, &demand, &p).unwrap();
    check_conservation(&t);

    let pr = &t.pairs;
    assert_eq!(pr.assigned, [40.0, 10.0, 7.5, 6.0, 0.0, 0.0, 0.0]);
    assert_eq!(pr.direct, [0.0, 0.0, 0.0, 0.0, 3.0, 0.0, 0.0]);
    assert_eq!(pr.unassigned, [0.0, 0.0, 0.0, 0.0, 0.0, 5.0, 0.0]);
    let pair = |k: usize| {
        [
            pr.travel_time[k].unwrap() * 60.0,
            pr.wait_time[k].unwrap() * 60.0,
            pr.walk_time[k].unwrap() * 60.0,
            pr.ride_time[k].unwrap() * 60.0,
            pr.rides[k].unwrap(),
        ]
    };
    let same = |got: [f64; 5], want: [f64; 5]| {
        assert!(
            got.iter().zip(&want).all(|(a, b)| close(*a, *b)),
            "{got:?} {want:?}"
        );
    };
    same(pair(0), [w_a + 960.0 + w_c, 360.0, w_a + w_c, 600.0, 1.0]);
    // waits 60 + 300 at A and 60 + 600 at C
    same(
        pair(1),
        [w_a + 2220.0 + w_d, 1020.0, w_a + w_d, 1200.0, 2.0],
    );
    // waits 60 + 200 at B and, for 2 of 3, 60 + 600 at C; rides of
    // 300 + 600 for 2 of 3 and 1020 for the third
    same(
        pair(2),
        [
            w_b + 1640.0 + w_d,
            260.0 + 440.0,
            w_b + w_d,
            940.0,
            1.0 + 2.0 / 3.0,
        ],
    );
    same(pair(3), [w_b + 600.0 + w_c, 260.0, w_b + w_c, 340.0, 1.0]);
    assert!(pr.travel_time[4..].iter().all(Option::is_none));

    // the loads: R1 A-B and B-C, R2 B-C and C-D
    let load = |route: &str, sequence: u32| row(&t, route, sequence).map(|k| t.segments.load[k]);
    assert!(close_opt(load("R1", 1), Some(50.0)));
    assert!(close_opt(load("R1", 2), Some(50.0 + 5.0 + 4.0)));
    assert!(close_opt(load("R2", 1), Some(2.5 + 2.0)));
    assert!(close_opt(load("R2", 2), Some(10.0 + 7.5)));
    assert_eq!(t.segments.load.len(), 4);
    let k = row(&t, "R2", 2).unwrap();
    assert_eq!(
        (&*t.segments.from_stop_id[k], &*t.segments.to_stop_id[k]),
        ("hand:C", "hand:D")
    );
    assert_eq!(t.segments.direction_id[k], Some(0));

    // the stops
    let st = &t.stops;
    let stop = |id: &str| {
        let k = stop_row(&t, id);
        [
            st.boardings[k],
            st.alightings[k],
            st.transfers_in[k],
            st.first_boardings[k],
        ]
    };
    let same = |got: [f64; 4], want: [f64; 4]| {
        assert!(
            got.iter().zip(&want).all(|(a, b)| close(*a, *b)),
            "{got:?} {want:?}"
        );
    };
    same(stop("A"), [50.0, 0.0, 0.0, 50.0]);
    same(stop("B"), [13.5, 0.0, 0.0, 13.5]);
    // at C: those for near C, and those of R1 who go on to D by R2
    same(stop("C"), [15.0, 40.0 + 6.0 + 15.0, 15.0, 0.0]);
    same(stop("D"), [0.0, 17.5, 0.0, 0.0]);

    // the routes
    let r = &t.routes;
    assert_eq!(r.route_id, ["R1", "R2"]);
    assert!(close(r.boardings[0], 59.0) && close(r.boardings[1], 19.5));
    assert!(close(r.passenger_hours[0], (50.0 + 59.0) * 300.0 / 3600.0));
    assert!(close(
        r.passenger_hours[1],
        (4.5 * 420.0 + 17.5 * 600.0) / 3600.0
    ));
    assert!(close(r.max_load[0], 59.0) && close(r.max_load[1], 17.5));
    assert_eq!(r.max_load_from_stop_id, ["hand:B", "hand:C"]);
    assert_eq!(r.max_load_to_stop_id, ["hand:C", "hand:D"]);

    // waits of a whole combined headway: the pair from A to C waits
    // 60 + 600
    let mut q = fs_params();
    q.wait_factor = 1.0;
    let t = assign_demand(&net, &o, &d, &demand[..1], &q).unwrap();
    assert!(close(t.pairs.wait_time[0].unwrap(), 11.0));

    // one ride: near A to near D has no strategy, and those from near B
    // all wait for R2
    let mut q = fs_params();
    q.max_rides = 1;
    let t = assign_demand(&net, &o, &d, &demand, &q).unwrap();
    check_conservation(&t);
    assert_eq!(t.pairs.unassigned[1], 10.0);
    assert!(close(
        t.pairs.travel_time[2].unwrap() * 60.0,
        w_b + 1680.0 + w_d
    ));
    assert_eq!(t.pairs.rides[2], Some(1.0));

    // a trip limit below the expected time of a pair leaves it out
    let mut q = fs_params();
    q.max_trip_duration = 30;
    let t = assign_demand(&net, &o, &d, &demand, &q).unwrap();
    check_conservation(&t);
    assert_eq!(t.pairs.assigned, [40.0, 0.0, 0.0, 6.0, 0.0, 0.0, 0.0]);
    assert_eq!(t.pairs.unassigned, [0.0, 10.0, 7.5, 0.0, 0.0, 5.0, 0.0]);

    // a window without departures: there are no lines
    let mut q = fs_params();
    q.departure_time = 11 * H;
    let t = assign_demand(&net, &o, &d, &demand, &q).unwrap();
    assert!(t.segments.load.is_empty());
    assert_eq!(t.pairs.unassigned[..4], [40.0, 10.0, 7.5, 6.0]);
    assert_eq!(t.pairs.direct[4], 3.0);
    // half of the window with departures: half the frequency. From A to
    // C by R1, 6 departures in 2 hours: 60 + 600 of wait
    let mut q = fs_params();
    q.departure_time = 9 * H;
    q.time_window = 120;
    q.max_trip_duration = 120;
    let t = assign_demand(&net, &o, &d, &demand[..1], &q).unwrap();
    assert!(close(t.pairs.wait_time[0].unwrap(), 11.0));
}

/// One line with a regular headway: the two methods load the same
/// segments with the same passengers and time the same walks and rides.
/// The waits differ by less than half a minute: by timetable a traveller
/// leaves on a whole minute and waits, over the minutes of the window,
/// 60 s and between 270 and 330 s more (the 10 departure minutes of a
/// headway, the walk to the stop deciding the seconds); the strategy
/// waits 60 s and half the headway, 300 s.
#[test]
fn one_regular_line_against_the_timetable() {
    let net = regular(false);
    let (o, d) = hand_points();
    let demand = [(0, 0, 40.0), (1, 0, 6.0), (1, 2, 3.0), (0, 3, 5.0)];
    let fs = assign_demand(&net, &o, &d, &demand, &fs_params()).unwrap();
    let mut p = fs_params();
    p.method = AssignMethod::Shortest;
    let sh = assign_demand(&net, &o, &d, &demand, &p).unwrap();
    check_conservation(&fs);
    assert_eq!(fs.segments, sh.segments);
    assert_eq!(fs.stops, sh.stops);
    assert_eq!(fs.routes.boardings, sh.routes.boardings);
    assert_eq!(fs.routes.max_load, sh.routes.max_load);
    assert_eq!(fs.routes.passenger_km, sh.routes.passenger_km);
    assert!(close(
        fs.routes.passenger_hours[0],
        sh.routes.passenger_hours[0]
    ));
    assert_eq!(fs.pairs.assigned, sh.pairs.assigned);
    assert_eq!(fs.pairs.direct, sh.pairs.direct);
    assert_eq!(fs.pairs.unassigned, sh.pairs.unassigned);
    assert_eq!(fs.pairs.rides, sh.pairs.rides);
    for k in 0..2 {
        assert!(close_opt(fs.pairs.walk_time[k], sh.pairs.walk_time[k]));
        assert!(close_opt(fs.pairs.ride_time[k], sh.pairs.ride_time[k]));
        assert!(close(fs.pairs.wait_time[k].unwrap(), 6.0));
        let by_timetable = sh.pairs.wait_time[k].unwrap();
        assert!(
            (5.5..6.5).contains(&by_timetable),
            "pair {k}: {by_timetable}"
        );
    }
}

/// A route of `frequencies.txt` is a line with the headway of its period,
/// and both methods board it after the same expected wait. A period that
/// covers part of the window counts for that part.
#[test]
fn a_frequency_route_is_a_line_with_its_headway() {
    let feed = |period: &str| {
        grid_network(
            "route_id,agency_id,route_short_name,route_long_name,route_type\nRF,AG,F,Freq,3\n",
            "route_id,service_id,trip_id,direction_id\nRF,WK,f1,0\n",
            "trip_id,arrival_time,departure_time,stop_id,stop_sequence\n\
f1,00:00:00,00:00:00,A,1\nf1,00:06:00,00:06:00,C,2\n",
            Some(&format!(
                "trip_id,start_time,end_time,headway_secs\n{period}\n"
            )),
        )
    };
    let (o, d) = hand_points();
    let demand = [(0, 0, 12.0)];
    let net = feed("f1,06:00:00,12:00:00,600");
    let fs = assign_demand(&net, &o, &d, &demand, &fs_params()).unwrap();
    let mut p = fs_params();
    p.method = AssignMethod::Shortest;
    let sh = assign_demand(&net, &o, &d, &demand, &p).unwrap();
    check_conservation(&fs);
    assert_eq!(fs.segments, sh.segments);
    assert_eq!(fs.stops, sh.stops);
    assert_eq!(sh.pairs.wait_time, [Some(6.0)]);
    assert!(close(fs.pairs.wait_time[0].unwrap(), 6.0));
    assert!(close(fs.pairs.ride_time[0].unwrap(), 6.0));
    assert!(close_opt(fs.pairs.travel_time[0], sh.pairs.travel_time[0]));
    assert!(close(fs.routes.passenger_hours[0], 1.2));
    // the period starts in the middle of the window: 3 departures in the
    // hour, a wait of 60 + 600
    let net = feed("f1,08:30:00,12:00:00,600");
    let fs = assign_demand(&net, &o, &d, &demand, &fs_params()).unwrap();
    assert!(close(fs.pairs.wait_time[0].unwrap(), 11.0));
    // two periods in the window, 30 minutes every 600 s and 30 every
    // 300 s: 9 departures, a wait of 60 + 200
    let net = feed("f1,06:00:00,08:30:00,600\nf1,08:30:00,12:00:00,300");
    let fs = assign_demand(&net, &o, &d, &demand, &fs_params()).unwrap();
    assert!(close(fs.pairs.wait_time[0].unwrap(), 260.0 / 60.0));
}

#[test]
fn parameters_that_cannot_be_honoured_are_refused() {
    let net = regular(true);
    let (o, d) = hand_points();
    let err = |p: &AssignParams| match assign_demand(&net, &o, &d, &[(0, 0, 1.0)], p) {
        Err(RouteError::Invalid(m)) => m,
        other => panic!("{other:?}"),
    };
    let mut p = fs_params();
    p.max_rides = 9;
    assert!(err(&p).contains("max_rides must be at most 8"));
    for bad in [0.0, -0.5, f64::NAN, f64::INFINITY] {
        p = fs_params();
        p.wait_factor = bad;
        assert!(err(&p).contains("wait_factor must be a positive number"));
    }
    // by timetable there is no wait factor
    p = hand_params();
    p.wait_factor = 1.0;
    assert!(err(&p).contains("wait_factor is a parameter of the method frequency_share"));
    // the checks of the demand and of the other parameters are the same
    p = fs_params();
    assert!(assign_demand(&net, &o, &d, &[(2, 0, 1.0)], &p).is_err());
    p.time_window = 0;
    assert!(assign_demand(&net, &o, &d, &[(0, 0, 1.0)], &p).is_err());
    let p = fs_params();
    let t = assign_demand(&net, &o, &d, &[], &p).unwrap();
    assert_eq!(t, DemandAssignment::default());
    p.cancel.cancel();
    assert_eq!(
        assign_demand(&net, &o, &d, &[(0, 0, 1.0)], &p),
        Err(RouteError::Cancelled)
    );
}

/// The largest loads of a table: `(route, from, to, load)`, the patterns
/// of a route added up.
fn largest(t: &DemandAssignment, n: usize) -> Vec<(String, String, String, f64)> {
    let r = &t.routes;
    let mut v: Vec<_> = (0..r.route_id.len())
        .map(|k| {
            (
                r.route_id[k].clone(),
                r.max_load_from_stop_id[k].clone(),
                r.max_load_to_stop_id[k].clone(),
                r.max_load[k],
            )
        })
        .collect();
    v.sort_by(|a, b| b.3.total_cmp(&a.3));
    v.truncate(n);
    v
}

/// The totals of a table in one line.
fn totals(name: &str, t: &DemandAssignment) -> String {
    let sum = |v: &[f64]| v.iter().sum::<f64>();
    let km: f64 = t.routes.passenger_km.iter().flatten().sum();
    let pr = &t.pairs;
    let mean = |v: &[Option<f64>]| {
        let w: f64 = (0..v.len())
            .filter_map(|k| v[k].map(|x| x * pr.assigned[k]))
            .sum();
        w / sum(&pr.assigned).max(1e-12)
    };
    format!(
        "{name}: assigned {:.1} direct {:.1} unassigned {:.1} | boardings {:.1} passenger-km \
         {:.0} passenger-hours {:.1} | segments {} routes {} (as many as {:.1} with equal \
         boardings) | mean time {:.2} wait {:.2} walk {:.2} ride {:.2} rides {:.3} | largest \
         {:?}",
        sum(&pr.assigned),
        sum(&pr.direct),
        sum(&pr.unassigned),
        sum(&t.stops.boardings),
        km,
        sum(&t.routes.passenger_hours),
        t.segments.load.len(),
        t.routes.route_id.len(),
        sum(&t.routes.boardings).powi(2) / t.routes.boardings.iter().map(|b| b * b).sum::<f64>(),
        mean(&pr.travel_time),
        mean(&pr.wait_time),
        mean(&pr.walk_time),
        mean(&pr.ride_time),
        mean(&pr.rides),
        largest(t, 3)
    )
}

/// The properties of any assignment by strategies, on a network and its
/// points, and the assignment by timetable beside it.
fn check_strategy_properties(
    name: &str,
    net: &Network,
    pts: &[(f64, f64)],
    demand: &[(u32, u32, f64)],
    window: i32,
) {
    let mut p = sample_params(window);
    p.method = AssignMethod::FrequencyShare;
    p.n_threads = 1;
    let one = assign_demand(net, pts, pts, demand, &p).unwrap();
    check_conservation(&one);
    assert!(one.segments.load.len() > 10, "the sample loads something");
    for k in 0..demand.len() {
        // all the trips of a pair have the same outcome
        let pr = &one.pairs;
        let parts = [pr.assigned[k], pr.direct[k], pr.unassigned[k]];
        assert_eq!(parts.iter().filter(|&&x| x > 0.0).count(), 1, "pair {k}");
        if let Some(t) = pr.travel_time[k] {
            assert!(t <= f64::from(p.max_trip_duration));
            assert!(pr.rides[k].unwrap() <= p.max_rides as f64 + 1e-9);
        }
    }

    // the number of threads changes nothing
    for threads in [2, 8] {
        p.n_threads = threads;
        let t = assign_demand(net, pts, pts, demand, &p).unwrap();
        assert_eq!(format!("{t:?}"), format!("{one:?}"), "{threads} threads");
    }
    p.n_threads = 0;
    check_parts(net, pts, pts, demand, &p, &one);

    // twice the demand, twice every load, to the last bit
    let double = assign_demand(net, pts, pts, &scaled(demand, 2.0), &p).unwrap();
    let twice = |v: &[f64]| v.iter().map(|x| x * 2.0).collect::<Vec<f64>>();
    assert_eq!(double.segments.load, twice(&one.segments.load));
    assert_eq!(double.segments.pattern, one.segments.pattern);
    assert_eq!(double.stops.boardings, twice(&one.stops.boardings));
    assert_eq!(double.stops.alightings, twice(&one.stops.alightings));
    assert_eq!(double.stops.transfers_in, twice(&one.stops.transfers_in));
    assert_eq!(double.routes.boardings, twice(&one.routes.boardings));
    assert_eq!(double.routes.max_load, twice(&one.routes.max_load));
    assert_eq!(
        double.routes.passenger_hours,
        twice(&one.routes.passenger_hours)
    );
    assert_eq!(double.pairs.assigned, twice(&one.pairs.assigned));
    assert_eq!(double.pairs.travel_time, one.pairs.travel_time);

    // the demand split between two calls, pair by pair, adds up
    let (mut a, mut b) = (Vec::new(), Vec::new());
    for (k, &row) in demand.iter().enumerate() {
        if k % 3 == 0 { &mut a } else { &mut b }.push(row);
    }
    let (ta, tb) = (
        assign_demand(net, pts, pts, &a, &p).unwrap(),
        assign_demand(net, pts, pts, &b, &p).unwrap(),
    );
    let sum = |v: &[f64]| v.iter().sum::<f64>();
    assert!(close(
        sum(&ta.segments.load) + sum(&tb.segments.load),
        sum(&one.segments.load)
    ));
    assert!(close(
        sum(&ta.stops.boardings) + sum(&tb.stops.boardings),
        sum(&one.stops.boardings)
    ));
    let mut by_segment: BTreeMap<(u32, u32), f64> = BTreeMap::new();
    for t in [&ta, &tb] {
        for k in 0..t.segments.load.len() {
            *by_segment
                .entry((t.segments.pattern[k], t.segments.stop_sequence[k]))
                .or_insert(0.0) += t.segments.load[k];
        }
    }
    assert_eq!(by_segment.len(), one.segments.load.len());
    for k in 0..one.segments.load.len() {
        let key = (one.segments.pattern[k], one.segments.stop_sequence[k]);
        assert!(close(by_segment[&key], one.segments.load[k]));
    }

    // only the pairs that walk: nothing is loaded
    let walkers: Vec<(u32, u32, f64)> = (0..demand.len())
        .filter(|&k| one.pairs.direct[k] > 0.0)
        .map(|k| demand[k])
        .collect();
    assert!(!walkers.is_empty(), "the sample has pairs that walk");
    let w = assign_demand(net, pts, pts, &walkers, &p).unwrap();
    assert!(w.segments.load.is_empty() && w.stops.stop_id.is_empty());
    assert!(w.pairs.direct.iter().all(|&x| x > 0.0));

    // more rides allowed never make a pair slower, and a larger wait
    // factor never makes it faster
    let mut q = p.clone();
    q.max_rides = 2;
    let fewer = assign_demand(net, pts, pts, demand, &q).unwrap();
    check_conservation(&fewer);
    q = p.clone();
    q.wait_factor = 1.0;
    let random = assign_demand(net, pts, pts, demand, &q).unwrap();
    check_conservation(&random);
    for k in 0..demand.len() {
        if let Some(t) = fewer.pairs.travel_time[k] {
            assert!(one.pairs.travel_time[k].unwrap() <= t * (1.0 + 1e-12));
        }
        if let (Some(t), Some(slow)) = (one.pairs.travel_time[k], random.pairs.travel_time[k]) {
            assert!(t <= slow * (1.0 + 1e-12));
        }
    }

    // beside the assignment by timetable
    p.method = AssignMethod::Shortest;
    let sh = assign_demand(net, pts, pts, demand, &p).unwrap();
    eprintln!("{name}, {} pairs, window {window}", demand.len());
    eprintln!("  {}", totals("shortest", &sh));
    eprintln!("  {}", totals("frequency_share", &one));
    // the outcomes of the pairs are close: the two methods search the
    // same streets and the same service
    let sum = |v: &[f64]| v.iter().sum::<f64>();
    let (x, y) = (sum(&one.pairs.assigned), sum(&sh.pairs.assigned));
    assert!((x - y).abs() < 0.05 * y, "{x} {y}");
}

#[test]
fn the_strategy_sums_hold_on_the_sample_with_frequencies() {
    let Some(dir) = crate::sample_data::spo() else {
        return;
    };
    let net = crate::build_from_dir(dir, &Default::default()).unwrap();
    let pts = spo_points(dir);
    let pts = &pts[..pts.len().min(60)];
    let demand = random_demand(pts.len() as u32, 0.3, 5);
    check_strategy_properties("spo", &net, pts, &demand, 60);
}

#[test]
fn the_strategy_sums_hold_on_the_sample_with_timetables() {
    let Some(dir) = crate::sample_data::poa() else {
        return;
    };
    let net = crate::build_from_dir(&dir, &Default::default()).unwrap();
    let pts = poa_points(40);
    let demand = random_demand(pts.len() as u32, 0.3, 5);
    check_strategy_properties("poa", &net, &pts, &demand, 60);
}
