//! The table of trips (`AssignParams::by_trip`) on hand-made feeds, where
//! the passengers on each vehicle are known, on a scenario network, and
//! its refusal with the method that has no trips.

use super::*;
use crate::{apply_transit_scenario, HeadwayPeriod, StretchTimes, TransitModification};

/// The rows of the table of trips as `(pattern, trip_id, period start,
/// stop_sequence, from, to, departure, load)`.
type TripRow = (u32, String, Option<i32>, u32, String, String, i32, f64);

fn rows(t: &DemandAssignment) -> Vec<TripRow> {
    let tr = t.trips.as_ref().unwrap();
    (0..tr.load.len())
        .map(|k| {
            (
                tr.pattern[k],
                tr.trip_id[k].clone(),
                tr.frequency_start[k],
                tr.stop_sequence[k],
                tr.from_stop_id[k].clone(),
                tr.to_stop_id[k].clone(),
                tr.departure[k],
                tr.load[k],
            )
        })
        .collect()
}

fn same_rows(got: &[TripRow], want: &[TripRow]) {
    assert_eq!(got.len(), want.len(), "{got:?}\n{want:?}");
    for (g, w) in got.iter().zip(want) {
        assert_eq!(
            (&g.0, &g.1, g.2, g.3, &g.4, &g.5, g.6),
            (&w.0, &w.1, w.2, w.3, &w.4, &w.5, w.6),
            "{got:?}\n{want:?}"
        );
        assert!(close(g.7, w.7), "{g:?} {w:?}");
    }
}

fn pattern_of(net: &Network, route: &str) -> u32 {
    let pat = transit_patterns(net, false).unwrap();
    pat.patterns
        .route_id
        .iter()
        .position(|r| r == route)
        .unwrap() as u32
}

/// The seconds of the walk from the first origin to stop A.
fn walk_to_a(net: &Network, p: &AssignParams) -> i32 {
    let (o, d) = hand_points();
    let trace = choices(net, &o, &d, &[(0, 0, 1.0)], p);
    trace
        .iter()
        .find_map(|(_, _, c)| match c {
            MinuteChoice::Transit { access, .. } => Some(*access),
            _ => None,
        })
        .unwrap()
}

/// Over 40 minutes from 08:00, the trips from near A to near C take
/// three vehicles: R1 at 08:10, RX at 08:24 and R1 again at 08:30
/// (afterwards there is none); those from near B to near D take the
/// vehicle of R2 that leaves B at 08:27 or the next one, at 08:47 (riding
/// R1 to C first would arrive no sooner, with one ride more).
#[test]
fn the_passengers_on_each_vehicle_of_the_hand_made_feed() {
    let net = hand();
    let (o, d) = hand_points();
    let mut p = hand_params();
    p.time_window = 40;
    p.by_trip = true;
    let demand = [(0, 0, 40.0), (1, 1, 8.0), (1, 2, 3.0)];
    let t = assign_demand(&net, &o, &d, &demand, &p).unwrap();
    check_conservation(&t);
    check_trips(&net, &t);
    let mut off = p.clone();
    off.by_trip = false;
    let without = assign_demand(&net, &o, &d, &demand, &off).unwrap();
    assert!(without.trips.is_none());
    assert_eq!(format!("{:?}", without_trips(&t)), format!("{without:?}"));

    // a traveller who leaves at minute m is at A at m + w_a and boards
    // what leaves 60 s later or after: away from those boundaries
    let w_a = walk_to_a(&net, &p);
    let ready = |m: i32| 60 * m + w_a + 60;
    for m in 0..40 {
        assert!(![10 * M, 24 * M, 30 * M].contains(&ready(m)), "{m}");
    }
    let count = |a: i32, b: i32| (0..40).filter(|&m| a < ready(m) && ready(m) < b).count() as f64;
    let (on_a1, on_x1, on_a2) = (
        count(i32::MIN, 10 * M),
        count(10 * M, 24 * M),
        count(24 * M, 30 * M),
    );
    assert!(on_a1 >= 5.0 && on_x1 >= 10.0 && on_a2 >= 5.0);
    let share_c = 40.0 / 40.0;
    // from near B, the departure each minute boards, read from its wait
    let trace = choices(&net, &o, &d, &[(1, 1, 1.0)], &p);
    let (mut on_b1, mut on_b2) = (0.0, 0.0);
    for (_, minute, c) in &trace {
        if let MinuteChoice::Transit { wait, access, .. } = c {
            let board = 60 * *minute as i32 + access + wait;
            if board == 27 * M {
                on_b1 += 1.0;
            } else {
                assert_eq!(board, 47 * M);
                on_b2 += 1.0;
            }
        }
    }
    assert!(on_b1 > 0.0 && on_b2 > 0.0);
    let share_b = 8.0 / 40.0;

    let (r1, rx, r2) = (
        pattern_of(&net, "R1"),
        pattern_of(&net, "RX"),
        pattern_of(&net, "R2"),
    );
    let row = |p, trip: &str, seq, from: &str, to: &str, dep, load| -> TripRow {
        (
            p,
            trip.into(),
            None,
            seq,
            format!("hand:{from}"),
            format!("hand:{to}"),
            dep,
            load,
        )
    };
    let mut want = vec![
        row(r1, "a1", 1, "A", "B", 8 * H + 10 * M, share_c * on_a1),
        row(r1, "a1", 2, "B", "C", 8 * H + 15 * M, share_c * on_a1),
        row(r1, "a2", 1, "A", "B", 8 * H + 30 * M, share_c * on_a2),
        row(r1, "a2", 2, "B", "C", 8 * H + 35 * M, share_c * on_a2),
        row(rx, "x1", 1, "A", "C", 8 * H + 24 * M, share_c * on_x1),
        row(r2, "b1", 1, "B", "C", 8 * H + 27 * M, share_b * on_b1),
        row(r2, "b1", 2, "C", "D", 8 * H + 32 * M, share_b * on_b1),
        row(r2, "b2", 1, "B", "C", 8 * H + 47 * M, share_b * on_b2),
        row(r2, "b2", 2, "C", "D", 8 * H + 52 * M, share_b * on_b2),
    ];
    want.sort_by_key(|r| (r.0, r.1.clone(), r.3));
    same_rows(&rows(&t), &want);

    // the same on one thread or many, and in parts
    for threads in [2, 8] {
        p.n_threads = threads;
        let again = assign_demand(&net, &o, &d, &demand, &p).unwrap();
        assert_eq!(format!("{again:?}"), format!("{t:?}"));
    }
    check_parts(&net, &o, &d, &demand, &p, &t);
}

/// `RF` runs A-C in 6 minutes every 10 minutes until 08:10 and every 5
/// minutes from then on, without fixed times: the passengers of the first
/// minutes board a vehicle of the first period, the others one of the
/// second, and the table has a row for each period.
#[test]
fn a_frequency_trip_has_a_row_per_period() {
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
    let demand = [(0, 0, 20.0)];
    let t = assign_demand(&net, &o, &d, &demand, &p).unwrap();
    check_trips(&net, &t);
    // ready at r = 60 m + w_a + 60: the first period boards at r + 300
    // while that is not after 08:10, the second at max(r, 08:10) + 150
    let w_a = walk_to_a(&net, &p);
    let first = (0..20)
        .filter(|m| 60 * m + w_a + 60 + 300 <= 10 * M)
        .count() as f64;
    assert!((1.0..20.0).contains(&first), "{first}");
    let rf = pattern_of(&net, "RF");
    let row = |start: i32, load: f64| -> TripRow {
        (
            rf,
            "f1".into(),
            Some(start),
            1,
            "hand:A".into(),
            "hand:C".into(),
            0,
            load,
        )
    };
    same_rows(
        &rows(&t),
        &[row(6 * H, first), row(8 * H + 10 * M, 20.0 - first)],
    );
    assert_eq!(t.segments.load, [20.0]);
    check_parts(&net, &o, &d, &demand, &p, &t);
}

/// On a network of a scenario, the trips the scenario adds (more
/// departures of R1, a new route by frequency) are rows of the table that
/// join to the tables of that network.
#[test]
fn the_trips_of_a_scenario_network() {
    let net = hand();
    let more = TransitModification::scale_frequency(["R1"], 3.0);
    let new = TransitModification::add_route(
        "RN",
        ["hand:A", "hand:B"],
        [HeadwayPeriod::new(8 * H, 9 * H, 4 * M)],
        StretchTimes::Times(vec![3 * M]),
    );
    let scen = apply_transit_scenario(&net, &[more, new]).unwrap();
    let (o, d) = hand_points();
    let mut p = hand_params();
    p.time_window = 40;
    p.by_trip = true;
    let demand = [(0, 0, 40.0), (0, 1, 10.0), (1, 1, 8.0), (0, 2, 6.0)];
    let t = assign_demand(&scen, &o, &d, &demand, &p).unwrap();
    check_conservation(&t);
    check_trips(&scen, &t);
    let before = transit_patterns(&net, false).unwrap();
    let tr = t.trips.as_ref().unwrap();
    let added: HashSet<&str> = tr
        .trip_id
        .iter()
        .map(String::as_str)
        .filter(|id| !before.trips.trip_id.iter().any(|b| b == id))
        .collect();
    assert!(added.iter().any(|id| id.starts_with("a")), "{added:?}");
    assert!(
        (0..tr.load.len()).any(|k| tr.route_id[k] == "RN" && tr.frequency_start[k].is_some()),
        "{tr:?}"
    );
    let mut off = p.clone();
    off.by_trip = false;
    let without = assign_demand(&scen, &o, &d, &demand, &off).unwrap();
    assert_eq!(format!("{:?}", without_trips(&t)), format!("{without:?}"));
    check_parts(&scen, &o, &d, &demand, &p, &t);
}

#[test]
fn the_table_of_trips_is_refused_with_frequency_share() {
    let net = hand();
    let (o, d) = hand_points();
    let mut p = hand_params();
    p.method = AssignMethod::FrequencyShare;
    p.by_trip = true;
    match assign_demand(&net, &o, &d, &[(0, 0, 1.0)], &p) {
        Err(RouteError::Invalid(m)) => {
            assert!(
                m.contains("by_trip") && m.contains("frequency_share"),
                "{m}"
            )
        }
        other => panic!("{other:?}"),
    }
    assert!(crate::unstable::assign_demand_part(&net, &o, &d, &[(0, 0, 1.0)], &p, 0, 1).is_err());
}
