//! Public transport scenarios on a feed small enough to know every time
//! by hand, against networks built from the feed with the same changes
//! written into it, and on the sample networks against feeds rewritten by
//! a second implementation of the rules, on the GTFS tables.

// the parameters are set as a caller outside the crate has to set them
#![allow(clippy::field_reassign_with_default)]

use super::*;
use crate::shared::Shared;
use crate::street::build::network_from_extract;
use crate::street::link::tests::{jittered_grid, Rng};
use crate::transit::layer::FeedCheck;
use crate::{
    apply_transit_scenario, transit_patterns, transit_scenario_summary, transit_supply,
    ItineraryParams, SupplyParams, TransitParams, TransitPatterns, TripOptionsParams,
};
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::fmt::Write as _;

pub(super) const H: i32 = 3600;
pub(super) const M: i32 = 60;
/// A Monday, on which the service `WK` of the hand-made feed and the
/// services of the samples run, and the Saturday after it (`SA`).
pub(super) const MONDAY: u32 = 20190513;
pub(super) const SATURDAY: u32 = 20190518;

// ---------------------------------------------------------------------
// The hand-made feed

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Trip {
    id: String,
    route: &'static str,
    service: &'static str,
    direction: &'static str,
    block: &'static str,
    /// Stop, arrival, departure.
    calls: Vec<(&'static str, i32, i32)>,
}

/// A feed over the stops A, B, C and D: its trips and the rows of its
/// `frequencies.txt` (trip, start, end, headway, exact times).
#[derive(Clone)]
pub(super) struct Feed {
    trips: Vec<Trip>,
    frequencies: Vec<(&'static str, i32, i32, i32, bool)>,
}

/// A trip of route `R1` from A to D that leaves at `dep`: ten minutes to
/// B, a minute there, `b_to_c` seconds to C, half a minute there, and
/// 7 min 15 s to D.
fn out(id: &str, dep: i32, b_to_c: i32) -> Trip {
    let b = dep + 600;
    let c = b + 60 + b_to_c;
    let d = c + 30 + 435;
    Trip {
        id: id.to_string(),
        route: "R1",
        service: "WK",
        direction: "0",
        block: "",
        calls: vec![
            ("A", dep, dep),
            ("B", b, b + 60),
            ("C", c, c + 30),
            ("D", d, d),
        ],
    }
}

/// A trip of route `R1` from D to A that leaves at `dep`, ten minutes
/// between stops.
fn back(id: &str, dep: i32) -> Trip {
    Trip {
        id: id.to_string(),
        route: "R1",
        service: "WK",
        direction: "1",
        block: "",
        calls: (0..4)
            .map(|k| {
                (
                    ["D", "C", "B", "A"][k],
                    dep + 600 * k as i32,
                    dep + 600 * k as i32,
                )
            })
            .collect(),
    }
}

/// A trip of route `R2` from A to C, without a direction.
fn across(id: &str, dep: i32, minutes: i32) -> Trip {
    Trip {
        id: id.to_string(),
        route: "R2",
        service: "WK",
        direction: "",
        block: "",
        calls: vec![("A", dep, dep), ("C", dep + minutes * M, dep + minutes * M)],
    }
}

/// Route `R1` by timetable: five trips from A to D on weekdays (the
/// third slower between B and C, the first and the last in the block
/// `X`), one on Saturdays, three from D to A. Route `R2` from A to C: the
/// frequency trip `F1` (every 20 minutes exactly from 10:00 to 11:00,
/// every 10 minutes from 16:00 to 18:00) and the scheduled trip `G1` at
/// noon, in one pattern. The patterns: 0 is `R2`, 1 is `R1` from A to D,
/// 2 is `R1` from D to A.
pub(super) fn base() -> Feed {
    let mut trips = vec![
        out("T1", 6 * H, 600),
        out("T2", 6 * H + 20 * M, 600),
        out("T3", 6 * H + 40 * M, 720),
        out("T4", 7 * H, 600),
        out("T5", 7 * H + 30 * M, 600),
        out("Z1", 5 * H, 600),
        back("U1", 6 * H + 35 * M),
        back("U2", 7 * H + 5 * M),
        back("U3", 7 * H + 45 * M),
        across("F1", 9 * H, 15),
        across("G1", 12 * H, 15),
    ];
    trips[0].block = "X";
    trips[4].block = "X";
    trips[5].service = "SA";
    Feed {
        trips,
        frequencies: vec![
            ("F1", 10 * H, 11 * H, 1200, true),
            ("F1", 16 * H, 18 * H, 600, false),
        ],
    }
}

impl Feed {
    fn trip(&mut self, id: &str) -> &mut Trip {
        self.trips.iter_mut().find(|t| t.id == id).unwrap()
    }

    fn without(mut self, ids: &[&str]) -> Feed {
        self.trips.retain(|t| !ids.contains(&t.id.as_str()));
        self.frequencies.retain(|f| !ids.contains(&f.0));
        self
    }

    fn with(mut self, trip: Trip) -> Feed {
        self.trips.push(trip);
        self
    }
}

pub(super) const LAT0: f64 = -30.0;
pub(super) const LON0: f64 = -51.2;
pub(super) const STEP: f64 = 0.002;
/// Rows and columns of the stops A, B, C and D on the grid of streets.
pub(super) const STOPS: [(&str, f64, f64); 4] = [
    ("A", 0.5, 0.7),
    ("B", 2.5, 2.7),
    ("C", 4.5, 4.5),
    ("D", 6.3, 6.5),
];

/// The network of a feed, on a grid of streets that is the same for
/// every feed.
pub(super) fn build(feed: &Feed) -> Network {
    let net = build_zip(&feed_zip(feed));
    assert_eq!(net.layer().n_linked_stops(), 4);
    net
}

/// The network of the bytes of a feed named `hand.zip`, on the grid of
/// streets.
pub(super) fn build_zip(zip: &[u8]) -> Network {
    let mut street = network_from_extract(jittered_grid(&mut Rng(7), 8, LAT0, LON0, STEP));
    let feed = Ok((std::path::PathBuf::from("dir/hand.zip"), Cow::Borrowed(zip)));
    let mut layer = TransitLayer::from_feeds([feed], Default::default(), FeedCheck::None).unwrap();
    layer.link_stops(&mut street);
    Network::new(street, layer)
}

/// The `.zip` of a feed.
pub(super) fn feed_zip(feed: &Feed) -> Vec<u8> {
    use crate::gtfs::zip::tests::make_zip;
    let mut stops = String::from("stop_id,stop_lat,stop_lon\n");
    for (name, r, c) in STOPS {
        writeln!(stops, "{name},{},{}", LAT0 + r * STEP, LON0 + c * STEP).unwrap();
    }
    let hms = |s: i32| format!("{:02}:{:02}:{:02}", s / H, s / M % 60, s % 60);
    let mut trips = String::from("route_id,service_id,trip_id,direction_id,block_id\n");
    let mut times = String::from("trip_id,arrival_time,departure_time,stop_id,stop_sequence\n");
    for t in &feed.trips {
        writeln!(
            trips,
            "{},{},{},{},{}",
            t.route, t.service, t.id, t.direction, t.block
        )
        .unwrap();
        for (k, (stop, arr, dep)) in t.calls.iter().enumerate() {
            writeln!(
                times,
                "{},{},{},{stop},{}",
                t.id,
                hms(*arr),
                hms(*dep),
                k + 1
            )
            .unwrap();
        }
    }
    let mut frequencies = String::from("trip_id,start_time,end_time,headway_secs,exact_times\n");
    for (trip, start, end, headway, exact) in &feed.frequencies {
        let exact = u8::from(*exact);
        writeln!(
            frequencies,
            "{trip},{},{},{headway},{exact}",
            hms(*start),
            hms(*end)
        )
        .unwrap();
    }
    let files: Vec<(&str, Vec<u8>)> = vec![
        (
            "agency.txt",
            b"agency_id,agency_name,agency_url,agency_timezone\nAG,Agency,http://a,America/Recife\n"
                .to_vec(),
        ),
        ("stops.txt", stops.into_bytes()),
        (
            "routes.txt",
            b"route_id,agency_id,route_short_name,route_long_name,route_type\nR1,AG,10,Ten,3\nR2,AG,,Two,3\n"
                .to_vec(),
        ),
        ("trips.txt", trips.into_bytes()),
        ("stop_times.txt", times.into_bytes()),
        (
            "calendar.txt",
            b"service_id,monday,tuesday,wednesday,thursday,friday,saturday,sunday,start_date,end_date\n\
WK,1,1,1,1,1,0,0,20190101,20191231\nSA,0,0,0,0,0,1,0,20190101,20191231\n"
                .to_vec(),
        ),
        ("frequencies.txt", frequencies.into_bytes()),
    ];
    let files: Vec<(&str, &[u8])> = files.iter().map(|(n, b)| (*n, b.as_slice())).collect();
    make_zip(&files, true)
}

/// Points next to the stops of the hand-made network.
pub(super) fn hand_points() -> Vec<(f64, f64)> {
    STOPS
        .iter()
        .map(|&(_, r, c)| (LAT0 + (r + 0.2) * STEP, LON0 + (c - 0.1) * STEP))
        .collect()
}

// ---------------------------------------------------------------------
// What is compared

/// The timetable of a network as text: the tables of
/// `transit_patterns()` with the stop times, and the supply of a date by
/// pattern.
pub(super) fn tables(net: &Network, date: u32) -> String {
    let mut p = SupplyParams::default();
    p.by = crate::SupplyBy::Pattern;
    format!(
        "{:?}\n{:?}",
        transit_patterns(net, true).unwrap(),
        transit_supply(net, date, &p).unwrap()
    )
}

/// What the routing functions return on `net` from each point to each
/// other at `time` on `date`, as text.
pub(super) fn routing(
    net: &Network,
    pts: &[(f64, f64)],
    date: u32,
    time: i32,
    threads: usize,
) -> String {
    let mut out = String::new();
    let mut tp = TransitParams::default();
    tp.date = date;
    tp.departure_time = time;
    tp.time_window = 60;
    tp.percentiles = vec![25, 50, 75];
    tp.seed = Some(42);
    tp.n_threads = threads;
    tp.max_trip_duration = 180;
    let matrix = crate::transit_travel_time_matrix(net, pts, pts, &tp);
    writeln!(out, "matrix: {matrix:?}").unwrap();
    let expanded = crate::expanded_travel_time_matrix(net, pts, pts, &tp);
    writeln!(out, "expanded: {expanded:?}").unwrap();
    let mut from = Vec::new();
    let mut to = Vec::new();
    for (i, &a) in pts.iter().enumerate() {
        for (j, &b) in pts.iter().enumerate() {
            if i != j && (i + j) % 2 == 1 {
                from.push(a);
                to.push(b);
            }
        }
    }
    let mut ip = ItineraryParams::default();
    ip.date = date;
    ip.departure_time = time;
    ip.time_window = 60;
    ip.max_trip_duration = 180;
    ip.n_threads = threads;
    for shortest in [true, false] {
        ip.shortest_path = shortest;
        let its = crate::detailed_itineraries(net, &from, &to, &ip);
        writeln!(out, "itineraries: {its:?}").unwrap();
    }
    let mut op = TripOptionsParams::default();
    op.date = date;
    op.departure_time = time;
    op.time_window = 60;
    op.max_trip_duration = 180;
    op.itineraries = true;
    let options = crate::trip_options(net, &from, &to, &op);
    writeln!(out, "options: {options:?}").unwrap();
    out
}

/// Timetable and routing of the hand-made network, at the times its
/// trips run.
fn hand_all(net: &Network) -> String {
    let pts = hand_points();
    let mut out = tables(net, MONDAY);
    for (date, time) in [
        (MONDAY, 6 * H),
        (MONDAY, 7 * H),
        (MONDAY, 10 * H),
        (MONDAY, 16 * H + 30 * M),
        (MONDAY, 11 * H + 30 * M),
        (SATURDAY, 4 * H + 30 * M),
    ] {
        out += &routing(net, &pts, date, time, 1);
    }
    out
}

/// The scenario `modifications` of the hand-made network, checked
/// against the network built from `expected`: same timetable, same
/// routes found.
fn scenario_is(modifications: &[TransitModification], expected: &Feed) -> Network {
    let original = build(&base());
    let before = hand_all(&original);
    let scenario = apply_transit_scenario(&original, modifications).unwrap();
    let rebuilt = build(expected);
    let (a, b) = (hand_all(&scenario), hand_all(&rebuilt));
    if a != b {
        let (ta, tb) = (tables(&scenario, MONDAY), tables(&rebuilt, MONDAY));
        assert_eq!(
            ta, tb,
            "the timetable of the scenario is not that of the feed"
        );
        panic!("the scenario routes differently from the network built from the feed");
    }
    assert_ne!(a, before, "a scenario that changes nothing that is seen");
    assert_eq!(hand_all(&original), before, "the original changed");
    assert!(scenario.shares_streets_with(&original));
    scenario
}

/// Whether the two patterns hold the same trips in memory (not copies),
/// and the same stops.
fn same_memory(a: &Pattern, b: &Pattern) -> bool {
    let stops = std::sync::Arc::ptr_eq(&a.stops, &b.stops)
        && std::sync::Arc::ptr_eq(&a.pickups, &b.pickups)
        && std::sync::Arc::ptr_eq(&a.dropoffs, &b.dropoffs);
    assert!(stops, "the stops of a pattern were copied");
    Shared::ptr_eq(&a.trips, &b.trips)
}

pub(super) fn period(mut m: TransitModification, start: i32, end: i32) -> TransitModification {
    m.start = Some(start);
    m.end = Some(end);
    m
}

pub(super) fn direction(mut m: TransitModification, d: u8) -> TransitModification {
    m.direction_id = Some(d);
    m
}

/// The one row of the summary: patterns, trips before and after,
/// departures before and after.
fn counts(net: &Network) -> (u32, u32, u32, u64, u64) {
    let s = transit_scenario_summary(net);
    assert_eq!(s.len(), 1);
    assert_eq!(s.modification, [1]);
    (
        s.patterns[0],
        s.trips_before[0],
        s.trips_after[0],
        s.departures_before[0],
        s.departures_after[0],
    )
}

/// `(trip_id, first departure)` of the trips of a pattern, in order.
fn trips_of(net: &Network, pattern: u32) -> Vec<(String, i32)> {
    let t = transit_patterns(net, false).unwrap().trips;
    (0..t.trip_id.len())
        .filter(|&k| t.pattern[k] == pattern)
        .map(|k| (t.trip_id[k].clone(), t.first_departure[k]))
        .collect()
}

#[test]
fn the_patterns_of_the_hand_made_feed() {
    let net = build(&base());
    let t = transit_patterns(&net, false).unwrap();
    assert_eq!(t.patterns.route_id, ["R2", "R1", "R1"]);
    assert_eq!(t.patterns.n_trips, [2, 6, 3]);
    assert_eq!(t.patterns.direction_id, [None, Some(0), Some(1)]);
    assert!(transit_scenario_summary(&net).is_empty());
}

#[test]
fn more_scheduled_trips_in_a_period() {
    // T1, T2 and T3 leave from 06:00 to 06:40; T4 leaves at 07:00, the
    // end of the period, and is not in it. Three trips become six, at
    // the positions 0, 0.4, 0.8, 1.2, 1.6 and 2 among the old ones.
    let m = period(
        direction(TransitModification::scale_frequency(["R1"], 2.0), 0),
        6 * H,
        7 * H,
    );
    let mut expected = base()
        .with(out("T1:s1", 6 * H + 8 * M, 600))
        .with(out("T2:s1", 6 * H + 24 * M, 600))
        .with(out("T3:s1", 6 * H + 32 * M, 720));
    *expected.trip("T2") = out("T2", 6 * H + 16 * M, 600);
    let net = scenario_is(&[m], &expected);
    assert_eq!(counts(&net), (1, 3, 6, 0, 0));
    let trips = trips_of(&net, 1);
    let ids: Vec<&str> = trips.iter().map(|t| t.0.as_str()).collect();
    assert_eq!(
        ids,
        ["Z1", "T1", "T1:s1", "T2", "T2:s1", "T3:s1", "T3", "T4", "T5"]
    );
    // the trip that keeps its name keeps its block; a new one has none
    let v = crate::transit_vehicles(&net, MONDAY, &Default::default()).unwrap();
    let block = |id: &str| {
        let k = v.blocks.trip_id.iter().position(|t| t == id).unwrap();
        v.blocks.block_id[k].clone()
    };
    assert_eq!(block("T1"), Some("X".to_string()));
    assert_eq!(block("T1:s1"), None);
}

#[test]
fn fewer_scheduled_trips() {
    // from A to D, five weekday trips become three (2.5 rounds up): the
    // first, the third and the fifth; the Saturday trip is a group of
    // one and stays. From D to A, three become two: the first and the
    // last.
    let m = TransitModification::scale_frequency(["R1"], 0.5);
    let expected = base().without(&["T2", "T4", "U2"]);
    let net = scenario_is(&[m], &expected);
    assert_eq!(counts(&net), (2, 9, 6, 0, 0));
}

#[test]
fn trips_between_two_old_ones_are_interpolated() {
    // five trips at 06:00, 06:20, 06:40, 07:00 and 07:30 become four, at
    // the positions 0, 4/3, 8/3 and 4: 06:00, 06:26:40 (a third of the
    // way from T2 to T3, nearer T2), 06:53:20 (two thirds of the way
    // from T3 to T4, nearer T4) and 07:30. T3 is gone.
    let m = direction(TransitModification::scale_frequency(["R1"], 0.8), 0);
    let mut expected = base().without(&["T3"]);
    *expected.trip("T2") = out("T2", 6 * H + 26 * M + 40, 600);
    *expected.trip("T4") = out("T4", 6 * H + 53 * M + 20, 600);
    let net = scenario_is(&[m], &expected);
    assert_eq!(counts(&net), (1, 6, 5, 0, 0));
}

#[test]
fn headways_of_a_part_of_the_periods() {
    // from 10:30 to 17:00 the headways halve: the period 10:00-11:00 is
    // split at 10:30 and 16:00-18:00 at 17:00. G1, a single scheduled
    // trip at noon, is selected and stays.
    let m = period(
        TransitModification::scale_frequency(["R2"], 2.0),
        10 * H + 30 * M,
        17 * H,
    );
    let mut expected = base();
    expected.frequencies = vec![
        ("F1", 10 * H, 10 * H + 30 * M, 1200, true),
        ("F1", 10 * H + 30 * M, 11 * H, 600, true),
        ("F1", 16 * H, 17 * H, 300, false),
        ("F1", 17 * H, 18 * H, 600, false),
    ];
    let net = scenario_is(&[m], &expected);
    // 10:30 and 10:50; 16:00 to 16:50: 8 departures; then 3 and 12
    assert_eq!(counts(&net), (1, 1, 1, 8, 15));

    // a headway cannot go below a second, and is rounded: 1200 / 7 and
    // 600 / 7
    let m = TransitModification::scale_frequency(["R2"], 7.0);
    let mut expected = base();
    expected.frequencies = vec![
        ("F1", 10 * H, 11 * H, 171, true),
        ("F1", 16 * H, 18 * H, 86, false),
    ];
    scenario_is(&[m], &expected);
    let m = TransitModification::scale_frequency(["R2"], 1e9);
    let net = apply_transit_scenario(&build(&base()), &[m]).unwrap();
    let f = transit_patterns(&net, false).unwrap().frequencies;
    assert_eq!(f.headway, [1, 1]);
}

#[test]
fn trips_removed() {
    // one trip by its id
    let mut m = TransitModification::remove_trips(["R1"]);
    m.trip_ids = vec!["U2".to_string()];
    let net = scenario_is(&[m], &base().without(&["U2"]));
    assert_eq!(counts(&net), (1, 1, 0, 0, 0));

    // the trips that leave from 06:20 to 07:00, the end not included, in
    // both directions
    let m = period(
        TransitModification::remove_trips(["R1"]),
        6 * H + 20 * M,
        7 * H,
    );
    let net = scenario_is(&[m], &base().without(&["T2", "T3", "U1"]));
    assert_eq!(counts(&net), (2, 3, 0, 0, 0));

    // a part of a period of a frequency trip: 10:30 to 10:45 held one
    // departure (10:30)
    let m = period(
        TransitModification::remove_trips(["R2"]),
        10 * H + 30 * M,
        10 * H + 45 * M,
    );
    let mut expected = base();
    expected.frequencies = vec![
        ("F1", 10 * H, 10 * H + 30 * M, 1200, true),
        ("F1", 10 * H + 45 * M, 11 * H, 1200, true),
        ("F1", 16 * H, 18 * H, 600, false),
    ];
    let net = scenario_is(&[m], &expected);
    assert_eq!(counts(&net), (1, 0, 0, 1, 0));

    // the frequency trip, whole: its pattern is left with a scheduled
    // trip, and the network without frequencies
    let mut m = TransitModification::remove_trips(["R2"]);
    m.trip_ids = vec!["F1".to_string()];
    let net = scenario_is(&[m], &base().without(&["F1"]));
    assert_eq!(counts(&net), (1, 0, 0, 15, 0));
    assert!(!net.transit().unwrap().has_frequencies());
}

#[test]
fn a_pattern_without_trips_stays() {
    let mut m = TransitModification::remove_trips(["R1"]);
    m.patterns = vec![1];
    let original = build(&base());
    let net = apply_transit_scenario(&original, &[m]).unwrap();
    assert_eq!(counts(&net), (1, 6, 0, 0, 0));
    let t = transit_patterns(&net, true).unwrap();
    assert_eq!(t.patterns.pattern, [0, 1, 2]);
    assert_eq!(t.patterns.n_trips, [2, 0, 3]);
    assert_eq!(t.patterns.n_stops, [2, 4, 4]);
    assert_eq!(t.patterns.direction_id, [None, None, Some(1)]);
    assert_eq!(trips_of(&net, 2), trips_of(&original, 2));
    // it routes as the network built without those trips, whose patterns
    // are numbered without the empty one
    let rebuilt = build(&base().without(&["T1", "T2", "T3", "T4", "T5", "Z1"]));
    let pts = hand_points();
    for (date, time) in [
        (MONDAY, 6 * H),
        (MONDAY, 10 * H),
        (SATURDAY, 4 * H + 30 * M),
    ] {
        let renumbered =
            routing(&rebuilt, &pts, date, time, 1).replace("pattern: Some(1)", "pattern: Some(2)");
        assert_eq!(routing(&net, &pts, date, time, 1), renumbered);
    }
    // saved and read back with its empty pattern
    let back = Network::from_bytes(&net.to_bytes()).unwrap();
    assert_eq!(hand_all(&back), hand_all(&net));
    // and the trips of a later scenario cannot be found there
    let mut m = TransitModification::adjust_speed(["R1"], 2.0);
    m.patterns = vec![1];
    let e = apply_transit_scenario(&net, &[m]).unwrap_err().to_string();
    assert!(e.contains("have no trips left"), "{e}");
}

#[test]
fn trips_faster_between_two_stops() {
    // twice as fast from B to D. T1: B at 06:11, 600 s to C become 300;
    // from B to D, 600 + 435 = 1035 s of running become 517.5, rounded up
    // to 518, so C to D takes 218 s. The half minute at C stays.
    let mut m = direction(TransitModification::adjust_speed(["R1"], 2.0), 0);
    m.trip_ids = vec!["T1".to_string(), "T3".to_string()];
    m.change = TransitChange::AdjustSpeed {
        factor: 2.0,
        from_stop_id: Some("hand:B".to_string()),
        to_stop_id: Some("hand:D".to_string()),
    };
    let mut expected = base();
    let t = 6 * H;
    expected.trip("T1").calls = vec![
        ("A", t, t),
        ("B", t + 600, t + 660),
        ("C", t + 960, t + 990),
        ("D", t + 1208, t + 1208),
    ];
    // T3: 720 s from B to C become 360; 1155 s to D become 577.5 -> 578
    let t = 6 * H + 40 * M;
    expected.trip("T3").calls = vec![
        ("A", t, t),
        ("B", t + 600, t + 660),
        ("C", t + 1020, t + 1050),
        ("D", t + 1268, t + 1268),
    ];
    let net = scenario_is(&[m], &expected);
    assert_eq!(counts(&net), (1, 2, 2, 0, 0));

    // the stretch from D to B is of the pattern from D to A alone; the
    // stops after it move with it
    let mut m = TransitModification::adjust_speed(["R1"], 0.5);
    m.change = TransitChange::AdjustSpeed {
        factor: 0.5,
        from_stop_id: Some("hand:D".to_string()),
        to_stop_id: Some("hand:B".to_string()),
    };
    let mut expected = base();
    for (id, t) in [
        ("U1", 6 * H + 35 * M),
        ("U2", 7 * H + 5 * M),
        ("U3", 7 * H + 45 * M),
    ] {
        expected.trip(id).calls = vec![
            ("D", t, t),
            ("C", t + 1200, t + 1200),
            ("B", t + 2400, t + 2400),
            ("A", t + 3000, t + 3000),
        ];
    }
    let net = scenario_is(&[m], &expected);
    assert_eq!(counts(&net), (1, 3, 3, 0, 0));
}

#[test]
fn a_frequency_trip_slower_in_a_period_is_divided() {
    // half the speed from 10:30 to 17:00: F1 keeps its times before and
    // after, a new trip has the slower times in between; G1, at noon, is
    // slower too
    let m = period(
        TransitModification::adjust_speed(["R2"], 0.5),
        10 * H + 30 * M,
        17 * H,
    );
    let mut expected = base().with(across("F1:a1", 9 * H, 30));
    *expected.trip("G1") = across("G1", 12 * H, 30);
    expected.frequencies = vec![
        ("F1", 10 * H, 10 * H + 30 * M, 1200, true),
        ("F1", 17 * H, 18 * H, 600, false),
        ("F1:a1", 10 * H + 30 * M, 11 * H, 1200, true),
        ("F1:a1", 16 * H, 17 * H, 600, false),
    ];
    let net = scenario_is(&[m], &expected);
    assert_eq!(counts(&net), (1, 1, 1, 8, 8));

    // all its periods inside: the trip itself is slower
    let m = period(
        TransitModification::adjust_speed(["R2"], 0.5),
        10 * H,
        18 * H,
    );
    let mut expected = base();
    *expected.trip("F1") = across("F1", 9 * H, 30);
    *expected.trip("G1") = across("G1", 12 * H, 30);
    let net = scenario_is(&[m], &expected);
    assert_eq!(counts(&net), (1, 1, 1, 15, 15));
}

#[test]
fn modifications_follow_one_another() {
    // the trips the first one adds are there for the second and third
    let double = period(
        direction(TransitModification::scale_frequency(["R1"], 2.0), 0),
        6 * H,
        7 * H,
    );
    let mut drop = TransitModification::remove_trips(["R1"]);
    drop.trip_ids = vec!["T2:s1".to_string(), "T3".to_string()];
    let mut fast = TransitModification::adjust_speed(["R1"], 2.0);
    fast.trip_ids = vec!["T1:s1".to_string()];
    let mut expected = base()
        .without(&["T3"])
        .with(out("T3:s1", 6 * H + 32 * M, 720));
    *expected.trip("T2") = out("T2", 6 * H + 16 * M, 600);
    let t = 6 * H + 8 * M;
    expected.trips.push(Trip {
        calls: vec![
            ("A", t, t),
            ("B", t + 300, t + 360),
            ("C", t + 660, t + 690),
            // 1635 s of running become 817.5 -> 818
            ("D", t + 908, t + 908),
        ],
        ..out("T1:s1", t, 600)
    });
    let original = build(&base());
    let all = scenario_is(&[double.clone(), drop.clone(), fast.clone()], &expected);
    let s = transit_scenario_summary(&all);
    assert_eq!(s.modification, [1, 2, 3]);
    assert_eq!(s.kind, ["scale_frequency", "remove_trips", "adjust_speed"]);
    assert_eq!(s.route_id, ["R1", "R1", "R1"]);
    assert_eq!(s.factor, [Some(2.0), None, Some(2.0)]);
    assert_eq!(
        (&s.trips_before, &s.trips_after),
        (&vec![3, 2, 1], &vec![6, 0, 1])
    );
    // a scenario of a scenario is the scenario of both, and its summary
    // goes on from the first
    let first = apply_transit_scenario(&original, std::slice::from_ref(&double)).unwrap();
    let then = apply_transit_scenario(&first, &[drop, fast]).unwrap();
    assert_eq!(hand_all(&then), hand_all(&all));
    assert_eq!(transit_scenario_summary(&then), s);
    assert_eq!(transit_scenario_summary(&first).len(), 1);
    // names stay unique when trips are added twice
    let again = apply_transit_scenario(&first, &[double]).unwrap();
    let ids: Vec<String> = trips_of(&again, 1).into_iter().map(|t| t.0).collect();
    let unique: HashSet<&String> = ids.iter().collect();
    assert_eq!(unique.len(), ids.len(), "{ids:?}");
    assert_eq!(ids.len(), 15); // Z1, the 6 that became 12, T4 and T5
}

#[test]
fn nothing_to_change_changes_nothing() {
    let original = build(&base());
    let before = hand_all(&original);
    let same_patterns = |net: &Network| {
        let (a, b) = (&original.layer().patterns, &net.layer().patterns);
        a.len() == b.len() && a.iter().zip(b).all(|(x, y)| same_memory(x, y))
    };
    let empty = apply_transit_scenario(&original, &[]).unwrap();
    assert_eq!(hand_all(&empty), before);
    assert!(same_patterns(&empty) && transit_scenario_summary(&empty).is_empty());
    // a factor of 1, also where a period would be split or a trip divided
    let whole = [
        TransitModification::scale_frequency(["R1", "R2"], 1.0),
        TransitModification::adjust_speed(["R1", "R2"], 1.0),
        period(
            TransitModification::scale_frequency(["R2"], 1.0),
            10 * H + 30 * M,
            17 * H,
        ),
        period(
            TransitModification::adjust_speed(["R2"], 1.0),
            10 * H + 30 * M,
            17 * H,
        ),
        // rounds to the same number of trips, and to the same headways
        TransitModification::scale_frequency(["R1"], 1.09),
        TransitModification::scale_frequency(["R2"], 1.0004),
    ];
    let net = apply_transit_scenario(&original, &whole).unwrap();
    assert_eq!(hand_all(&net), before);
    assert!(same_patterns(&net));
    let s = transit_scenario_summary(&net);
    assert_eq!(s.patterns, [0; 6]);
    assert_eq!(s.trips_before, s.trips_after);
    assert_eq!(s.departures_before, s.departures_after);
    assert_eq!(s.trips_before, [10, 10, 1, 1, 9, 1]);
    assert_eq!(s.departures_before, [15, 15, 8, 8, 0, 15]);
}

#[test]
fn only_the_changed_patterns_are_copied() {
    let original = build(&base());
    let m = direction(TransitModification::adjust_speed(["R1"], 1.5), 1);
    let net = apply_transit_scenario(&original, &[m]).unwrap();
    assert!(net.shares_streets_with(&original));
    let (a, b) = (original.layer(), net.layer());
    let shared: Vec<bool> = (0..3)
        .map(|p| same_memory(&a.patterns[p], &b.patterns[p]))
        .collect();
    assert_eq!(shared, [true, true, false]);
    assert!(Shared::ptr_eq(&a.stop_ids, &b.stop_ids));
    assert!(Shared::ptr_eq(&a.stop_vertex, &b.stop_vertex));
    assert!(Shared::ptr_eq(&a.patterns_for_stop, &b.patterns_for_stop));
    assert!(Shared::ptr_eq(&a.services, &b.services));
    assert!(Shared::ptr_eq(&a.shapes, &b.shapes));
    // a clone holds everything
    let copy = original.clone();
    assert!(copy.shares_streets_with(&original));
    assert!(same_memory(&copy.layer().patterns[2], &a.patterns[2]));
}

#[test]
fn a_scenario_is_saved_whole() {
    let original = build(&base());
    let mods = [
        period(
            TransitModification::scale_frequency(["R1", "R2"], 2.0),
            6 * H,
            17 * H,
        ),
        period(
            TransitModification::remove_trips(["R1"]),
            7 * H,
            7 * H + 10 * M,
        ),
        TransitModification::adjust_speed(["R2"], 1.25),
    ];
    let net = apply_transit_scenario(&original, &mods).unwrap();
    let bytes = net.to_bytes();
    let back = Network::from_bytes(&bytes).unwrap();
    assert_eq!(back.to_bytes(), bytes);
    assert_eq!(hand_all(&back), hand_all(&net));
    let s = transit_scenario_summary(&back);
    assert_eq!(s, transit_scenario_summary(&net));
    assert_eq!(s.len(), 3);
    // and goes on as a network
    let more = apply_transit_scenario(&back, &[TransitModification::remove_trips(["R2"])]).unwrap();
    assert_eq!(transit_scenario_summary(&more).modification, [1, 2, 3, 4]);
}

#[test]
fn what_cannot_be_applied_is_an_error() {
    let net = build(&base());
    let error = |m: TransitModification| {
        apply_transit_scenario(&net, &[TransitModification::remove_trips(["R2"]), m])
            .unwrap_err()
            .to_string()
    };
    let check = |m: TransitModification, start: &str, has: &str| {
        let e = error(m);
        assert!(e.starts_with(start) && e.contains(has), "{e}");
    };
    let scale = |f: f64| TransitModification::scale_frequency(["R1"], f);
    check(
        TransitModification::remove_trips(["R9"]),
        "modification 2 (remove_trips): ",
        "no route with the route_id 'R9'",
    );
    check(
        TransitModification::remove_trips(Vec::<String>::new()),
        "modification 2 (remove_trips): ",
        "no route_id was given",
    );
    for f in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        check(
            scale(f),
            "modification 2 (scale_frequency): ",
            "factor must be a positive number",
        );
        check(
            TransitModification::adjust_speed(["R1"], f),
            "modification 2 (adjust_speed): ",
            "factor must be",
        );
    }
    check(scale(1e9), "modification 2 (scale_frequency): ", "too many");
    let mut m = scale(2.0);
    m.patterns = vec![7];
    check(
        m,
        "modification 2",
        "there is no pattern 7: the network has 3 patterns",
    );
    let mut m = scale(2.0);
    m.patterns = vec![0];
    check(m, "modification 2", "pattern 0 is of route 'R2'");
    let mut m = scale(2.0);
    m.trip_ids = vec!["T1".into(), "nope".into()];
    check(
        m,
        "modification 2",
        "no trip with the trip_id 'nope' on the routes 'R1'",
    );
    let mut m = scale(2.0);
    m.patterns = vec![2];
    m.trip_ids = vec!["T1".into()];
    check(
        m,
        "modification 2",
        "no trip with the trip_id 'T1' on the routes 'R1' in the patterns selected",
    );
    // R2 was emptied by the first modification of the scenario
    check(
        TransitModification::adjust_speed(["R2"], 2.0),
        "modification 2",
        "have no trips left",
    );
    let mut m = TransitModification::adjust_speed(["R1"], 2.0);
    m.direction_id = Some(2);
    check(m, "modification 2", "direction_id must be 0 or 1, not 2");
    let lone = |m: TransitModification| apply_transit_scenario(&net, &[m]).unwrap_err().to_string();
    let e = lone(direction(TransitModification::remove_trips(["R2"]), 0));
    assert!(
        e.contains("no trip of the routes 'R2' selected has the direction_id 0"),
        "{e}"
    );
    let e = lone(period(scale(2.0), 8 * H + 30 * M, 9 * H));
    assert!(e.contains("from 08:30:00 to 09:00:00"), "{e}");
    let e = lone(period(
        TransitModification::remove_trips(["R2"]),
        11 * H,
        12 * H,
    ));
    assert!(
        e.contains("no frequency period runs, from 11:00:00 to 12:00:00"),
        "{e}"
    );
    let e = lone(period(scale(2.0), 9 * H, 9 * H));
    assert!(e.contains("must end after it starts"), "{e}");
    let stretch = |from: Option<&str>, to: Option<&str>| {
        let mut m = TransitModification::adjust_speed(["R2"], 2.0);
        m.change = TransitChange::AdjustSpeed {
            factor: 2.0,
            from_stop_id: from.map(String::from),
            to_stop_id: to.map(String::from),
        };
        lone(m)
    };
    assert!(stretch(Some("hand:A"), None).contains("go together"));
    assert!(stretch(Some("A"), Some("hand:C")).contains("no stop with the stop_id 'A'"));
    assert!(
        stretch(Some("hand:C"), Some("hand:A")).contains("calls at 'hand:C' and then at 'hand:A'")
    );
    assert!(stretch(Some("hand:A"), Some("hand:A")).contains("calls at"));
    // nothing was applied
    assert_eq!(hand_all(&net), hand_all(&build(&base())));
    // without public transport
    let streets = Network::new(
        network_from_extract(jittered_grid(&mut Rng(7), 8, LAT0, LON0, STEP)),
        TransitLayer::default(),
    );
    let e = apply_transit_scenario(&streets, &[])
        .unwrap_err()
        .to_string();
    assert!(e.contains("no public transport"), "{e}");
}

#[test]
fn the_original_routes_the_same_while_scenarios_are_derived() {
    let original = build(&base());
    let pts = hand_points();
    let before = routing(&original, &pts, MONDAY, 6 * H, 2);
    std::thread::scope(|s| {
        let deriving: Vec<_> = (0..4)
            .map(|k| {
                let original = &original;
                s.spawn(move || {
                    let mut last = String::new();
                    for round in 0..20 {
                        let f = 1.5 + f64::from(k) + f64::from(round) * 0.1;
                        let mods = [
                            TransitModification::scale_frequency(["R1", "R2"], f),
                            TransitModification::adjust_speed(["R1"], f),
                        ];
                        let net = apply_transit_scenario(original, &mods).unwrap();
                        last = tables(&net, MONDAY);
                    }
                    last
                })
            })
            .collect();
        for _ in 0..5 {
            assert_eq!(routing(&original, &pts, MONDAY, 6 * H, 2), before);
        }
        for t in deriving {
            assert_ne!(t.join().unwrap(), tables(&original, MONDAY));
        }
    });
    assert_eq!(routing(&original, &pts, MONDAY, 6 * H, 2), before);
    assert_eq!(hand_all(&original), hand_all(&build(&base())));
}

// ---------------------------------------------------------------------
// The sample networks: the GTFS files rewritten by a second
// implementation of the rules, which reads the tables of
// transit_patterns() and edits the text of trips.txt, stop_times.txt and
// frequencies.txt.

/// A CSV table as text.
pub(super) struct Csv {
    pub(super) header: Vec<String>,
    pub(super) rows: Vec<Vec<String>>,
}

impl Csv {
    pub(super) fn parse(bytes: &[u8]) -> Csv {
        let text = String::from_utf8_lossy(bytes);
        let text = text.trim_start_matches('\u{feff}');
        let mut records: Vec<Vec<String>> = Vec::new();
        let mut record: Vec<String> = Vec::new();
        let mut field = String::new();
        let mut quoted = false;
        let mut chars = text.chars().peekable();
        while let Some(c) = chars.next() {
            match (quoted, c) {
                (true, '"') if chars.peek() == Some(&'"') => {
                    chars.next();
                    field.push('"');
                }
                (true, '"') => quoted = false,
                (true, c) => field.push(c),
                (false, '"') => quoted = true,
                (false, ',') => record.push(std::mem::take(&mut field)),
                (false, '\r') => {}
                (false, '\n') => {
                    record.push(std::mem::take(&mut field));
                    records.push(std::mem::take(&mut record));
                }
                (false, c) => field.push(c),
            }
        }
        if !field.is_empty() || !record.is_empty() {
            record.push(field);
            records.push(record);
        }
        records.retain(|r| !(r.len() == 1 && r[0].is_empty()));
        let header = records.remove(0);
        Csv {
            header,
            rows: records,
        }
    }

    pub(super) fn col(&self, name: &str) -> usize {
        self.header
            .iter()
            .position(|h| h.trim() == name)
            .unwrap_or_else(|| panic!("no column {name}"))
    }

    pub(super) fn text(&self) -> Vec<u8> {
        let line = |r: &Vec<String>| {
            r.iter()
                .map(|f| {
                    if f.contains([',', '"', '\n']) {
                        format!("\"{}\"", f.replace('"', "\"\""))
                    } else {
                        f.clone()
                    }
                })
                .collect::<Vec<_>>()
                .join(",")
        };
        let mut out = line(&self.header) + "\n";
        for r in &self.rows {
            out += &line(r);
            out.push('\n');
        }
        out.into_bytes()
    }
}

/// The files of a zip archive, by name.
pub(super) fn unzip(bytes: &[u8]) -> Vec<(String, Vec<u8>)> {
    let archive = crate::gtfs::zip::Archive::from_bytes(bytes).unwrap();
    archive
        .entries
        .iter()
        .map(|e| (e.name.clone(), archive.read(e).unwrap()))
        .collect()
}

pub(super) fn hms(s: i32) -> String {
    format!("{:02}:{:02}:{:02}", s / H, s / M % 60, s % 60)
}

/// A trip as the tables of `transit_patterns()` give it.
#[derive(Clone, Debug)]
pub(super) struct TableTrip {
    pub(super) id: String,
    pub(super) pattern: u32,
    pub(super) service: String,
    pub(super) direction: Option<u8>,
    pub(super) arrivals: Vec<i32>,
    pub(super) departures: Vec<i32>,
    /// start, end, headway, exact times
    pub(super) periods: Vec<(i32, i32, i32, bool)>,
    pub(super) frequency: bool,
}

pub(super) fn table_trips(t: &TransitPatterns) -> Vec<TableTrip> {
    let st = t.stop_times.as_ref().unwrap();
    let mut out = Vec::new();
    let (mut at, mut f) = (0, 0);
    for k in 0..t.trips.trip_id.len() {
        let (id, pattern) = (&t.trips.trip_id[k], t.trips.pattern[k]);
        let mut trip = TableTrip {
            id: id.clone(),
            pattern,
            service: t.trips.service_id[k].clone(),
            direction: t.trips.direction_id[k],
            arrivals: Vec::new(),
            departures: Vec::new(),
            periods: Vec::new(),
            frequency: t.trips.frequency[k],
        };
        while at < st.trip_id.len() && st.trip_id[at] == *id && st.pattern[at] == pattern {
            if trip.arrivals.len() as u32 + 1 != st.stop_sequence[at] {
                break; // the next trip, of the same name
            }
            trip.arrivals.push(st.arrival[at]);
            trip.departures.push(st.departure[at]);
            at += 1;
        }
        let fr = &t.frequencies;
        while f < fr.trip_id.len() && fr.trip_id[f] == *id && fr.pattern[f] == pattern {
            trip.periods
                .push((fr.start[f], fr.end[f], fr.headway[f], fr.exact_times[f]));
            f += 1;
        }
        assert_eq!(trip.frequency, !trip.periods.is_empty());
        out.push(trip);
    }
    out
}

/// A modification, as the second implementation reads it.
#[derive(Clone, Debug)]
enum Rule {
    Scale(f64),
    Remove,
    /// The factor and the stretch, as stop ids of the network.
    Speed(f64, Option<(String, String)>),
}

#[derive(Clone, Debug)]
struct Spec {
    rule: Rule,
    routes: Vec<String>,
    direction: Option<u8>,
    start: Option<i32>,
    end: Option<i32>,
}

impl Spec {
    fn modification(&self) -> TransitModification {
        let mut m = match &self.rule {
            Rule::Scale(f) => TransitModification::scale_frequency(self.routes.clone(), *f),
            Rule::Remove => TransitModification::remove_trips(self.routes.clone()),
            Rule::Speed(f, stretch) => {
                let mut m = TransitModification::adjust_speed(self.routes.clone(), *f);
                m.change = TransitChange::AdjustSpeed {
                    factor: *f,
                    from_stop_id: stretch.as_ref().map(|s| s.0.clone()),
                    to_stop_id: stretch.as_ref().map(|s| s.1.clone()),
                };
                m
            }
        };
        m.direction_id = self.direction;
        m.start = self.start;
        m.end = self.end;
        m
    }
}

/// `x` rounded to a whole number, halves up.
fn round_up(x: f64) -> i64 {
    (x + 0.5).floor() as i64
}

/// The timetable `trips` after `spec`, by the rules as they are
/// documented, written a second time: the trips of each pattern in
/// order.
fn second_implementation(t: &TransitPatterns, trips: &[TableTrip], spec: &Spec) -> Vec<TableTrip> {
    let start = spec.start.map_or(i64::MIN, i64::from);
    let end = spec.end.map_or(i64::MAX, i64::from);
    let inside = |p: &(i32, i32, i32, bool)| {
        let (s, e) = (i64::from(p.0).max(start), i64::from(p.1).min(end));
        (s < e).then_some((s as i32, e as i32))
    };
    let selected = |trip: &TableTrip| {
        let route = &t.patterns.route_id[trip.pattern as usize];
        if !spec.routes.contains(route) {
            return false;
        }
        if spec.direction.is_some() && trip.direction != spec.direction {
            return false;
        }
        if trip.frequency {
            trip.periods.iter().any(|p| inside(p).is_some())
        } else {
            let d = i64::from(trip.departures[0]);
            start <= d && d < end
        }
    };
    // the positions of the stretch in a pattern
    let stops_of = |pattern: u32| -> Vec<&str> {
        let ps = &t.pattern_stops;
        (0..ps.pattern.len())
            .filter(|&k| ps.pattern[k] == pattern)
            .map(|k| ps.stop_id[k].as_str())
            .collect()
    };
    let stretch = |pattern: u32, n: usize| -> Option<(usize, usize)> {
        match &spec.rule {
            Rule::Speed(_, Some((from, to))) => {
                let stops = stops_of(pattern);
                let a = stops.iter().position(|s| s == from)?;
                let b = (a + 1..stops.len()).find(|&k| stops[k] == to)?;
                Some((a, b))
            }
            _ => Some((0, n - 1)),
        }
    };
    let pieces = |p: &(i32, i32, i32, bool)| {
        let (s, e) = inside(p).unwrap();
        let before = (p.0 < s).then_some((p.0, s, p.2, p.3));
        let after = (e < p.1).then_some((e, p.1, p.2, p.3));
        (before, (s, e, p.2, p.3), after)
    };
    let mut out: Vec<TableTrip> = Vec::new();
    let mut names: HashSet<(u32, String)> =
        trips.iter().map(|x| (x.pattern, x.id.clone())).collect();
    let mut new_name = |pattern: u32, id: &str, letter: char| {
        (1..)
            .map(|k| format!("{id}:{letter}{k}"))
            .find(|name| names.insert((pattern, name.clone())))
            .unwrap()
    };
    // scheduled trips to scale, by pattern and service, in order
    let mut groups: BTreeMap<(u32, String), Vec<&TableTrip>> = BTreeMap::new();
    for trip in trips {
        let n = trip.arrivals.len();
        if !selected(trip)
            || (matches!(spec.rule, Rule::Speed(..)) && stretch(trip.pattern, n).is_none())
        {
            out.push(trip.clone());
            continue;
        }
        match &spec.rule {
            Rule::Remove => {
                if trip.frequency {
                    let mut left = trip.clone();
                    left.periods.clear();
                    for p in &trip.periods {
                        if inside(p).is_none() {
                            left.periods.push(*p);
                        } else {
                            let (before, _, after) = pieces(p);
                            left.periods.extend(before);
                            left.periods.extend(after);
                        }
                    }
                    if !left.periods.is_empty() {
                        out.push(left);
                    }
                }
            }
            Rule::Scale(factor) => {
                if !trip.frequency {
                    groups
                        .entry((trip.pattern, trip.service.clone()))
                        .or_default()
                        .push(trip);
                    continue;
                }
                let mut scaled = trip.clone();
                scaled.periods.clear();
                for p in &trip.periods {
                    let headway = round_up(f64::from(p.2) / factor).max(1) as i32;
                    if inside(p).is_none() || headway == p.2 {
                        scaled.periods.push(*p);
                    } else {
                        let (before, mid, after) = pieces(p);
                        scaled.periods.extend(before);
                        scaled.periods.push((mid.0, mid.1, headway, mid.3));
                        scaled.periods.extend(after);
                    }
                }
                out.push(scaled);
            }
            Rule::Speed(factor, _) => {
                let (a, b) = stretch(trip.pattern, n).unwrap();
                let mut fast = trip.clone();
                // running seconds from the stop `a`, old and new
                let mut run = 0i64;
                let mut clock = i64::from(trip.departures[a]);
                let mut done = 0i64;
                for k in a + 1..=b {
                    run += i64::from(trip.arrivals[k] - trip.departures[k - 1]);
                    let new_run = round_up(run as f64 / factor);
                    clock += new_run - done;
                    done = new_run;
                    fast.arrivals[k] = clock as i32;
                    clock += i64::from(trip.departures[k] - trip.arrivals[k]);
                    fast.departures[k] = clock as i32;
                }
                let moved = (done - run) as i32;
                for k in b + 1..n {
                    fast.arrivals[k] += moved;
                    fast.departures[k] += moved;
                }
                let changed = fast.arrivals != trip.arrivals || fast.departures != trip.departures;
                if !trip.frequency || !changed {
                    out.push(fast);
                    continue;
                }
                let (mut within, mut outside) = (Vec::new(), Vec::new());
                for p in &trip.periods {
                    if inside(p).is_none() {
                        outside.push(*p);
                    } else {
                        let (before, mid, after) = pieces(p);
                        outside.extend(before);
                        within.push(mid);
                        outside.extend(after);
                    }
                }
                if outside.is_empty() {
                    out.push(fast);
                } else {
                    let mut stays = trip.clone();
                    stays.periods = outside;
                    out.push(stays);
                    fast.id = new_name(trip.pattern, &trip.id, 'a');
                    fast.periods = within;
                    out.push(fast);
                }
            }
        }
    }
    if let Rule::Scale(factor) = spec.rule {
        for group in groups.into_values() {
            let n = group.len();
            let m = if n == 1 {
                1
            } else {
                (round_up(n as f64 * factor) as usize).max(1)
            };
            if m == n {
                out.extend(group.into_iter().cloned());
                continue;
            }
            let d: Vec<f64> = group.iter().map(|x| f64::from(x.departures[0])).collect();
            // the departure and the model of each new trip
            let mut made: Vec<(i32, usize)> = Vec::new();
            for j in 0..m {
                // the position among the old trips, as a fraction
                let (num, den) = if m == 1 {
                    (n - 1, 2)
                } else {
                    (j * (n - 1), m - 1)
                };
                let (i, rest) = (num / den, num % den);
                if rest == 0 {
                    made.push((d[i] as i32, i));
                    continue;
                }
                // halves up; the products are whole and small, so the
                // division is the only rounding
                let part =
                    (rest as f64 * (d[i + 1] - d[i]) * 2.0 + den as f64) / (2.0 * den as f64);
                let dep = d[i] + part.floor();
                let model = if dep - d[i] <= d[i + 1] - dep {
                    i
                } else {
                    i + 1
                };
                made.push((dep as i32, model));
            }
            for (j, &(dep, model)) in made.iter().enumerate() {
                let gap = |x: i32| (x - group[model].departures[0]).abs();
                // the first of the nearest new trips of this model
                let keeper = (0..m)
                    .filter(|&k| made[k].1 == model)
                    .min_by_key(|&k| (gap(made[k].0), k))
                    .unwrap();
                let mut trip = group[model].clone();
                let shift = dep - trip.departures[0];
                trip.arrivals.iter_mut().for_each(|x| *x += shift);
                trip.departures.iter_mut().for_each(|x| *x += shift);
                if keeper != j {
                    trip.id = new_name(trip.pattern, &trip.id, 's');
                }
                out.push(trip);
            }
        }
    }
    out.sort_by(|a, b| {
        (a.pattern, a.departures[0], a.id.as_str()).cmp(&(
            b.pattern,
            b.departures[0],
            b.id.as_str(),
        ))
    });
    out
}

/// The feeds with `after` in place of `before`: the rows of `trips.txt`,
/// `stop_times.txt` and `frequencies.txt` of the trips that are gone
/// taken out, those of the trips whose times or periods changed written
/// again, and those of the new trips added after their model's (a trip
/// named `x:s1` or `x:a1` has the rows of `x`).
fn rewritten(
    net: &Network,
    feeds: &[(String, Vec<u8>)],
    t: &TransitPatterns,
    before: &[TableTrip],
    after: &[TableTrip],
) -> Vec<(String, Vec<u8>)> {
    let feed_ids = net.transit().unwrap().feed_ids();
    // the feed of each pattern, from the prefix of its stops
    let feed_of = |pattern: u32| -> usize {
        let k = t
            .pattern_stops
            .pattern
            .iter()
            .position(|&p| p == pattern)
            .unwrap();
        let stop = &t.pattern_stops.stop_id[k];
        (0..feed_ids.len())
            .filter(|&f| stop.starts_with(&format!("{}:", feed_ids[f])))
            .max_by_key(|&f| feed_ids[f].len())
            .unwrap()
    };
    let key = |x: &TableTrip| (feed_of(x.pattern), x.id.clone());
    let old: BTreeMap<(usize, String), &TableTrip> = before.iter().map(|x| (key(x), x)).collect();
    let new: BTreeMap<(usize, String), &TableTrip> = after.iter().map(|x| (key(x), x)).collect();
    assert_eq!(old.len(), before.len(), "trip ids are not unique in a feed");
    assert_eq!(
        new.len(),
        after.len(),
        "new trip ids are not unique in a feed"
    );
    let model = |id: &str| -> String {
        let mut id = id;
        while let Some((head, tail)) = id.rsplit_once(':') {
            let number = tail.len() > 1 && tail[1..].chars().all(|c| c.is_ascii_digit());
            if !(number && (tail.starts_with('s') || tail.starts_with('a'))) {
                break;
            }
            id = head;
        }
        id.to_string()
    };
    feeds
        .iter()
        .enumerate()
        .map(|(f, (name, bytes))| {
            let mut files = unzip(bytes);
            let gone = |id: &str| {
                old.contains_key(&(f, id.to_string())) && !new.contains_key(&(f, id.to_string()))
            };
            let added: Vec<&TableTrip> = new
                .iter()
                .filter(|(k, _)| k.0 == f && !old.contains_key(*k))
                .map(|(_, x)| *x)
                .collect();
            let changed = |id: &str| -> Option<&TableTrip> {
                let k = (f, id.to_string());
                let (a, b) = (old.get(&k)?, new.get(&k)?);
                (a.arrivals != b.arrivals || a.departures != b.departures || a.periods != b.periods)
                    .then_some(*b)
            };
            let mut has_frequencies = false;
            for (file, data) in &mut files {
                match file.as_str() {
                    "trips.txt" => {
                        let mut csv = Csv::parse(data);
                        let id = csv.col("trip_id");
                        let block = csv.header.iter().position(|h| h == "block_id");
                        let mut rows = Vec::new();
                        for r in &csv.rows {
                            if !gone(&r[id]) {
                                rows.push(r.clone());
                            }
                        }
                        for x in &added {
                            let m = model(&x.id);
                            let mut r = csv.rows.iter().find(|r| r[id] == m).unwrap().clone();
                            r[id] = x.id.clone();
                            // a trip added by scaling has no block
                            if let (Some(b), true) =
                                (block, x.id.rsplit_once(':').unwrap().1.starts_with('s'))
                            {
                                r[b] = String::new();
                            }
                            rows.push(r);
                        }
                        csv.rows = rows;
                        *data = csv.text();
                    }
                    "stop_times.txt" => {
                        let mut csv = Csv::parse(data);
                        let (id, seq) = (csv.col("trip_id"), csv.col("stop_sequence"));
                        let (arr, dep) = (csv.col("arrival_time"), csv.col("departure_time"));
                        let mut by_trip: BTreeMap<String, Vec<Vec<String>>> = BTreeMap::new();
                        let mut order = Vec::new();
                        for r in &csv.rows {
                            let list = by_trip.entry(r[id].clone()).or_default();
                            if list.is_empty() {
                                order.push(r[id].clone());
                            }
                            list.push(r.clone());
                        }
                        // the rows of a trip with the times of `x`
                        let timed = |rows: &Vec<Vec<String>>, x: &TableTrip| {
                            let mut rows = rows.clone();
                            rows.sort_by_key(|r| r[seq].trim().parse::<i64>().unwrap());
                            assert_eq!(rows.len(), x.arrivals.len(), "stop times of {}", x.id);
                            // a frequency trip's times count from its start
                            let base = if x.frequency { 5 * H } else { 0 };
                            for (k, r) in rows.iter_mut().enumerate() {
                                r[id] = x.id.clone();
                                r[arr] = hms(base + x.arrivals[k]);
                                r[dep] = hms(base + x.departures[k]);
                            }
                            rows
                        };
                        let mut rows = Vec::new();
                        for trip in &order {
                            if gone(trip) {
                                continue;
                            }
                            match changed(trip) {
                                Some(x) => rows.extend(timed(&by_trip[trip], x)),
                                None => rows.extend(by_trip[trip].iter().cloned()),
                            }
                        }
                        for x in &added {
                            rows.extend(timed(&by_trip[&model(&x.id)], x));
                        }
                        csv.rows = rows;
                        *data = csv.text();
                    }
                    "frequencies.txt" => {
                        has_frequencies = true;
                        let mut csv = Csv::parse(data);
                        let id = csv.col("trip_id");
                        let (start, end, headway) = (
                            csv.col("start_time"),
                            csv.col("end_time"),
                            csv.col("headway_secs"),
                        );
                        let exact = csv.header.iter().position(|h| h == "exact_times");
                        let width = csv.header.len();
                        let rows_of = |x: &TableTrip| -> Vec<Vec<String>> {
                            x.periods
                                .iter()
                                .map(|p| {
                                    let mut r = vec![String::new(); width];
                                    r[id] = x.id.clone();
                                    r[start] = hms(p.0);
                                    r[end] = hms(p.1);
                                    r[headway] = p.2.to_string();
                                    if let Some(e) = exact {
                                        r[e] = u8::from(p.3).to_string();
                                    } else {
                                        assert!(!p.3);
                                    }
                                    r
                                })
                                .collect()
                        };
                        let mut rows = Vec::new();
                        let mut written: HashSet<String> = HashSet::new();
                        for r in &csv.rows {
                            if gone(&r[id]) {
                                continue;
                            }
                            match changed(&r[id]) {
                                Some(x) => {
                                    if written.insert(x.id.clone()) {
                                        rows.extend(rows_of(x));
                                    }
                                }
                                None => rows.push(r.clone()),
                            }
                        }
                        for x in &added {
                            rows.extend(rows_of(x));
                        }
                        csv.rows = rows;
                        *data = csv.text();
                    }
                    _ => {}
                }
            }
            assert!(
                has_frequencies || added.iter().all(|x| !x.frequency),
                "a feed without frequencies.txt"
            );
            let files: Vec<(&str, &[u8])> = files
                .iter()
                .map(|(n, b)| (n.as_str(), b.as_slice()))
                .collect();
            (
                name.clone(),
                crate::gtfs::zip::tests::make_zip(&files, true),
            )
        })
        .collect()
}

/// A sample network: its `.pbf`, its feeds in the order they were
/// loaded, and the network.
pub(super) struct Sample {
    pub(super) pbf: Vec<u8>,
    pub(super) feeds: Vec<(String, Vec<u8>)>,
    pub(super) net: Network,
}

impl Sample {
    pub(super) fn read(dir: &str) -> Sample {
        let net = crate::build_from_dir(dir, &Default::default()).unwrap();
        let pbf = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .find(|p| p.extension().is_some_and(|e| e == "pbf"))
            .unwrap();
        let feeds = net
            .transit()
            .unwrap()
            .feed_reports()
            .iter()
            .map(|r| (r.file_name(), std::fs::read(&r.path).unwrap()))
            .collect();
        Sample {
            pbf: std::fs::read(pbf).unwrap(),
            feeds,
            net,
        }
    }

    pub(super) fn build(&self, feeds: &[(String, Vec<u8>)]) -> Network {
        let feeds: Vec<(&str, &[u8])> = feeds
            .iter()
            .map(|(n, b)| (n.as_str(), b.as_slice()))
            .collect();
        crate::build_from_bytes(&self.pbf, &feeds, &Default::default()).unwrap()
    }

    /// Places of stops of the patterns of `routes` that are linked to the
    /// streets, a few along the routes.
    pub(super) fn points(&self, routes: &[String], n: usize) -> Vec<(f64, f64)> {
        let t = transit_patterns(&self.net, false).unwrap();
        let stops = crate::transit_stops(&self.net);
        let mut seen = HashSet::new();
        let places: Vec<(f64, f64)> = (0..t.pattern_stops.pattern.len())
            .filter(|&k| routes.contains(&t.patterns.route_id[t.pattern_stops.pattern[k] as usize]))
            .map(|k| &t.pattern_stops.stop_id[k])
            .filter(|id| seen.insert(*id))
            .filter_map(|id| {
                let k = stops.stop_id.iter().position(|s| s == id)?;
                stops.linked_to_street[k].then_some(())?;
                Some((stops.lat[k]? + 0.0004, stops.lon[k]? - 0.0003))
            })
            .collect();
        let step = (places.len() / n).max(1);
        places.into_iter().step_by(step).take(n).collect()
    }

    /// The routes with the most stops linked to the streets, the first
    /// `n` of them.
    pub(super) fn linked_routes(&self, n: usize) -> Vec<String> {
        let t = transit_patterns(&self.net, false).unwrap();
        let stops = crate::transit_stops(&self.net);
        let linked: HashSet<&String> = (0..stops.stop_id.len())
            .filter(|&k| stops.linked_to_street[k])
            .map(|k| &stops.stop_id[k])
            .collect();
        let mut count: BTreeMap<&String, usize> = BTreeMap::new();
        for k in 0..t.pattern_stops.pattern.len() {
            if linked.contains(&t.pattern_stops.stop_id[k]) {
                *count
                    .entry(&t.patterns.route_id[t.pattern_stops.pattern[k] as usize])
                    .or_default() += 1;
            }
        }
        let mut by_size: Vec<(&String, usize)> = count.into_iter().collect();
        by_size.sort_by_key(|&(r, c)| (std::cmp::Reverse(c), r));
        by_size.into_iter().take(n).map(|x| x.0.clone()).collect()
    }

    /// The scenario `specs` on the sample, and the network built from
    /// the feeds rewritten by the second implementation: the same
    /// timetable and the same routes at `time`.
    fn check(&self, specs: &[Spec], time: i32, what: &str) {
        let t = transit_patterns(&self.net, true).unwrap();
        let before = table_trips(&t);
        let mut after = before.clone();
        for spec in specs {
            after = second_implementation(&t, &after, spec);
        }
        let feeds = rewritten(&self.net, &self.feeds, &t, &before, &after);
        let rebuilt = self.build(&feeds);
        let mods: Vec<TransitModification> = specs.iter().map(Spec::modification).collect();
        let started = std::time::Instant::now();
        let scenario = apply_transit_scenario(&self.net, &mods).unwrap();
        let took = started.elapsed();
        let s = transit_scenario_summary(&scenario);
        eprintln!(
            "{what}: applied in {took:.1?}; patterns {:?}, trips {:?} -> {:?}, departures {:?} -> {:?}",
            s.patterns, s.trips_before, s.trips_after, s.departures_before, s.departures_after
        );
        assert!(scenario.shares_streets_with(&self.net));
        let routes: Vec<String> = specs.iter().flat_map(|s| s.routes.clone()).collect();
        let pts = self.points(&routes, 8);
        assert!(pts.len() >= 4, "{what}: {} points", pts.len());
        let (a, b) = (tables(&scenario, MONDAY), tables(&rebuilt, MONDAY));
        if a != b {
            let (x, y) = (
                transit_patterns(&scenario, true).unwrap(),
                transit_patterns(&rebuilt, true).unwrap(),
            );
            assert_eq!(x.patterns, y.patterns, "{what}: patterns");
            assert_eq!(x.trips, y.trips, "{what}: trips");
            assert_eq!(x.frequencies, y.frequencies, "{what}: frequencies");
            assert_eq!(x.stop_times, y.stop_times, "{what}: stop times");
            panic!("{what}: the timetable of the scenario is not that of the rewritten feeds");
        }
        let original = routing(&self.net, &pts, MONDAY, time, 2);
        let (a, b) = (
            routing(&scenario, &pts, MONDAY, time, 2),
            routing(&rebuilt, &pts, MONDAY, time, 2),
        );
        assert!(
            a == b,
            "{what}: the scenario routes differently from the rewritten feeds"
        );
        assert!(a != original, "{what}: the scenario routes as the original");
        assert_eq!(
            routing(&self.net, &pts, MONDAY, time, 2),
            original,
            "{what}: the original changed"
        );
        // saved and read back
        let back = Network::from_bytes(&scenario.to_bytes()).unwrap();
        assert_eq!(
            tables(&back, MONDAY),
            tables(&scenario, MONDAY),
            "{what}: saved"
        );
        assert!(
            routing(&back, &pts, MONDAY, time, 2) == a,
            "{what}: saved, routing"
        );
        assert_eq!(transit_scenario_summary(&back), s);
    }
}

fn spec(rule: Rule, routes: &[&str]) -> Spec {
    Spec {
        rule,
        routes: routes.iter().map(|r| r.to_string()).collect(),
        direction: None,
        start: None,
        end: None,
    }
}

#[test]
fn sao_paulo_against_rewritten_feeds() {
    let Some(dir) = crate::sample_data::spo() else {
        return;
    };
    let sample = Sample::read(dir);
    let t = transit_patterns(&sample.net, false).unwrap();
    assert!(t.trips.frequency.iter().all(|&f| f));
    let routes = sample.linked_routes(3);
    let routes: Vec<&str> = routes.iter().map(String::as_str).collect();
    eprintln!("sao paulo: routes {routes:?}");
    assert_eq!(routes.len(), 3);
    let window = |mut s: Spec, start: i32, end: i32| {
        s.start = Some(start);
        s.end = Some(end);
        s
    };
    // each rule alone, whole and in a part of the day that cuts periods
    sample.check(
        &[spec(Rule::Scale(2.0), &routes)],
        14 * H,
        "spo, headways halved",
    );
    sample.check(
        &[window(
            spec(Rule::Scale(0.3), &routes),
            13 * H + 30 * M,
            14 * H + 40 * M,
        )],
        14 * H,
        "spo, headways longer in a period",
    );
    sample.check(
        &[window(
            spec(Rule::Remove, &routes[..1]),
            14 * H + 10 * M,
            14 * H + 45 * M,
        )],
        14 * H,
        "spo, a period removed",
    );
    sample.check(
        &[spec(Rule::Speed(1.7, None), &routes)],
        14 * H,
        "spo, faster",
    );
    let mut slow = window(
        spec(Rule::Speed(0.6, None), &routes),
        14 * H + 20 * M,
        16 * H,
    );
    slow.direction = Some(0);
    sample.check(
        &[slow.clone()],
        14 * H,
        "spo, slower in a period, one direction",
    );
    // a stretch: from the third stop of the first pattern of a route to
    // its sixth
    // of its pattern with the most trips
    let p = (0..t.patterns.pattern.len())
        .filter(|&p| t.patterns.route_id[p] == routes[0])
        .max_by_key(|&p| (t.patterns.n_trips[p], std::cmp::Reverse(p)))
        .unwrap() as u32;
    let stops: Vec<&String> = (0..t.pattern_stops.pattern.len())
        .filter(|&k| t.pattern_stops.pattern[k] == p)
        .map(|k| &t.pattern_stops.stop_id[k])
        .collect();
    let stretch = Some((stops[2].clone(), stops[5].clone()));
    sample.check(
        &[spec(Rule::Speed(0.25, stretch.clone()), &routes[..1])],
        14 * H,
        "spo, a stretch slower",
    );
    // the three together, one after the other
    sample.check(
        &[
            window(spec(Rule::Scale(3.0), &routes), 13 * H, 15 * H + 30 * M),
            slow,
            window(spec(Rule::Remove, &routes[1..2]), 14 * H + 30 * M, 15 * H),
            spec(Rule::Speed(1.3, stretch), &routes[..1]),
        ],
        14 * H,
        "spo, four modifications",
    );
}

#[test]
fn porto_alegre_against_rewritten_feeds() {
    let Some(dir) = crate::sample_data::poa() else {
        return;
    };
    let sample = Sample::read(&dir);
    let t = transit_patterns(&sample.net, false).unwrap();
    assert!(t.trips.frequency.iter().all(|&f| !f));
    // the three routes with the most trips whose ids are in one feed
    let mut n_trips: BTreeMap<&str, u32> = BTreeMap::new();
    for (p, route) in t.patterns.route_id.iter().enumerate() {
        *n_trips.entry(route).or_default() += t.patterns.n_trips[p];
    }
    let mut by_size: Vec<(&str, u32)> = n_trips.into_iter().collect();
    by_size.sort_by_key(|&(r, n)| (std::cmp::Reverse(n), r));
    let routes: Vec<&str> = by_size.iter().take(3).map(|x| x.0).collect();
    eprintln!("porto alegre: routes {by_size:?}", by_size = &by_size[..3]);
    let window = |mut s: Spec, start: i32, end: i32| {
        s.start = Some(start);
        s.end = Some(end);
        s
    };
    sample.check(
        &[window(spec(Rule::Scale(2.0), &routes), 13 * H, 16 * H)],
        14 * H,
        "poa, twice the trips in a period",
    );
    sample.check(
        &[spec(Rule::Scale(0.4), &routes)],
        14 * H,
        "poa, fewer trips",
    );
    sample.check(
        &[spec(Rule::Scale(1.37), &routes[..1])],
        14 * H,
        "poa, a third more trips",
    );
    sample.check(
        &[window(
            spec(Rule::Remove, &routes[..2]),
            14 * H + 5 * M,
            14 * H + 50 * M,
        )],
        14 * H,
        "poa, trips removed in a period",
    );
    let mut fast = window(spec(Rule::Speed(1.5, None), &routes), 12 * H, 17 * H);
    fast.direction = (0..t.trips.trip_id.len())
        .filter(|&k| routes.contains(&t.patterns.route_id[t.trips.pattern[k] as usize].as_str()))
        .find_map(|k| t.trips.direction_id[k]);
    sample.check(&[fast.clone()], 14 * H, "poa, faster in a period");
    // of its pattern with the most trips
    let p = (0..t.patterns.pattern.len())
        .filter(|&p| t.patterns.route_id[p] == routes[0])
        .max_by_key(|&p| (t.patterns.n_trips[p], std::cmp::Reverse(p)))
        .unwrap() as u32;
    let stops: Vec<&String> = (0..t.pattern_stops.pattern.len())
        .filter(|&k| t.pattern_stops.pattern[k] == p)
        .map(|k| &t.pattern_stops.stop_id[k])
        .collect();
    let stretch = Some((stops[1].clone(), stops[stops.len() - 2].clone()));
    sample.check(
        &[spec(Rule::Speed(0.5, stretch.clone()), &routes[..1])],
        14 * H,
        "poa, a stretch slower",
    );
    sample.check(
        &[
            window(spec(Rule::Scale(1.8), &routes), 13 * H, 16 * H),
            window(
                spec(Rule::Remove, &routes[1..2]),
                14 * H + 20 * M,
                14 * H + 40 * M,
            ),
            spec(Rule::Speed(0.8, stretch), &routes[..1]),
            fast,
        ],
        14 * H,
        "poa, four modifications",
    );
    // the whole network at once, for the time it takes
    let all: Vec<String> = {
        let mut r = t.patterns.route_id.clone();
        r.sort();
        r.dedup();
        r
    };
    let started = std::time::Instant::now();
    let net = apply_transit_scenario(
        &sample.net,
        &[
            TransitModification::scale_frequency(all.clone(), 1.5),
            TransitModification::adjust_speed(all, 1.1),
        ],
    )
    .unwrap();
    let s = transit_scenario_summary(&net);
    eprintln!(
        "porto alegre, every route scaled and faster: {:.1?}; patterns {:?} of {}, trips {:?} -> {:?}",
        started.elapsed(),
        s.patterns,
        t.patterns.pattern.len(),
        s.trips_before,
        s.trips_after
    );
}
