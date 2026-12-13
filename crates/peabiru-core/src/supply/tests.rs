//! The supply tables on a feed small enough to know every number by
//! hand, their sums on the sample networks, and the chaining against the
//! fewest vehicles found by trying every assignment.

// the parameters are set as a caller outside the crate has to set them
#![allow(clippy::field_reassign_with_default)]

use super::*;
use crate::street::build::network_from_extract;
use crate::street::link::tests::{jittered_grid, Rng};
use crate::transit::layer::FeedCheck;
use crate::{transit_patterns, Network};
use std::borrow::Cow;

const H: i32 = 3600;
const M: i32 = 60;

/// A Monday the services of the hand-made feed and of the samples run on.
const DATE: u32 = 20190513;

/// Two routes over three stops. `R1` runs both ways by timetable (five
/// trips A-B-C, four C-B-A; three of them in the block `X`, one trip of a
/// service that does not run on [`DATE`]); `R2` has one frequency trip
/// A-C without a direction, every 20 minutes from 10:00 to 11:00.
pub(crate) fn hand() -> Network {
    let (street, layer) = hand_parts();
    Network::new(street, layer)
}

/// The streets and the layer of [`hand`].
pub(crate) fn hand_parts() -> (StreetNetwork, TransitLayer) {
    use crate::gtfs::zip::tests::make_zip;
    let (lat0, lon0, step) = (-30.0, -51.2, 0.002);
    let mut street = network_from_extract(jittered_grid(&mut Rng(7), 8, lat0, lon0, step));
    let stop =
        |name: &str, r: f64, c: f64| format!("{name},{},{}\n", lat0 + r * step, lon0 + c * step);
    let stops = format!(
        "stop_id,stop_lat,stop_lon\n{}{}{}",
        stop("A", 0.5, 0.7),
        stop("B", 3.3, 3.7),
        stop("C", 6.3, 6.5)
    );
    let mut times = String::from("trip_id,arrival_time,departure_time,stop_id,stop_sequence\n");
    let hms = |s: i32| format!("{:02}:{:02}:{:02}", s / H, s / M % 60, s % 60);
    let mut trip = |id: &str, stops: [&str; 3], dep: i32, minutes: i32| {
        let mid = dep + minutes * M / 2;
        let end = dep + minutes * M;
        for (k, (s, t)) in stops.iter().zip([dep, mid, end]).enumerate() {
            times += &format!("{id},{},{},{s},{}\n", hms(t), hms(t), k + 1);
        }
    };
    let (out, back) = (["A", "B", "C"], ["C", "B", "A"]);
    trip("T1", out, 6 * H, 30);
    trip("T2", out, 6 * H + 20 * M, 30);
    trip("T3", out, 6 * H + 40 * M, 34);
    trip("T4", out, 7 * H, 30);
    trip("T5", out, 7 * H + 30 * M, 30);
    trip("U1", back, 6 * H + 35 * M, 30);
    trip("U2", back, 7 * H + 5 * M, 30);
    trip("U3", back, 7 * H + 45 * M, 30);
    trip("U4", back, 8 * H + 5 * M, 30);
    trip("Z1", out, 5 * H, 30);
    times += "F1,09:00:00,09:00:00,A,1\nF1,09:15:00,09:15:00,C,2\n";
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
        (
            "trips.txt",
            b"route_id,service_id,trip_id,direction_id,block_id\n\
R1,WK,T1,0,X\nR1,WK,T2,0,\nR1,WK,T3,0,\nR1,WK,T4,0,\nR1,WK,T5,0,X\n\
R1,WK,U1,1,X\nR1,WK,U2,1,\nR1,WK,U3,1,\nR1,WK,U4,1,\nR2,WK,F1,,\nR1,SA,Z1,0,\n"
                .to_vec(),
        ),
        ("stop_times.txt", times.into_bytes()),
        (
            "calendar.txt",
            b"service_id,monday,tuesday,wednesday,thursday,friday,saturday,sunday,start_date,end_date\n\
WK,1,1,1,1,1,0,0,20190101,20191231\nSA,0,0,0,0,0,1,0,20190101,20191231\n"
                .to_vec(),
        ),
        (
            "frequencies.txt",
            b"trip_id,start_time,end_time,headway_secs,exact_times\nF1,10:00:00,11:00:00,1200,1\n"
                .to_vec(),
        ),
    ];
    let files: Vec<(&str, &[u8])> = files.iter().map(|(n, b)| (*n, b.as_slice())).collect();
    let zip = make_zip(&files, true);
    let feed = Ok((std::path::PathBuf::from("dir/hand.zip"), Cow::Owned(zip)));
    let mut layer = TransitLayer::from_feeds([feed], Default::default(), FeedCheck::None).unwrap();
    layer.link_stops(&mut street);
    assert_eq!(layer.n_linked_stops(), 3);
    (street, layer)
}

fn three_bands() -> SupplyParams {
    let mut p = SupplyParams::default();
    p.time_bands = vec![(6 * H, 7 * H), (7 * H, 9 * H), (9 * H, 12 * H)];
    p
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9 * a.abs().max(b.abs()).max(1.0)
}

#[test]
fn the_frequencies_of_the_hand_made_feed() {
    let net = hand();
    let t = transit_patterns(&net, false).unwrap();
    let f = &t.frequencies;
    assert_eq!(f.trip_id, ["F1"]);
    assert_eq!(f.pattern, [0]);
    assert_eq!((f.start[0], f.end[0], f.headway[0]), (10 * H, 11 * H, 1200));
    assert_eq!(f.exact_times, [true]);
    // the pattern of F1 is that of the trip of the same name
    let row = t.trips.trip_id.iter().position(|id| id == "F1").unwrap();
    assert_eq!(t.trips.pattern[row], 0);
    assert!(t.trips.frequency[row]);
}

#[test]
fn the_supply_of_the_hand_made_feed() {
    let net = hand();
    let pat = transit_patterns(&net, false).unwrap();
    // the length of each pattern: R2 A-C, R1 A-B-C, R1 C-B-A
    let length: Vec<f64> = (0..3u32)
        .map(|p| {
            let last = pat.pattern_stops.pattern.iter().rposition(|&x| x == p);
            pat.pattern_stops.shape_dist[last.unwrap()].unwrap()
        })
        .collect();
    assert!(length.iter().all(|&m| m > 500.0), "{length:?}");

    let s = crate::transit_supply(&net, DATE, &three_bands()).unwrap();
    assert_eq!(s.by, SupplyBy::RouteDirection);
    assert_eq!(s.pattern, None);
    // R2 comes first in the network (its trip F1 is the first by id)
    assert_eq!(s.route_id, ["R2", "R1", "R1", "R1", "R1"]);
    let short: Vec<Option<&str>> = s.route_short_name.iter().map(|x| x.as_deref()).collect();
    assert_eq!(
        short,
        [None, Some("10"), Some("10"), Some("10"), Some("10")]
    );
    assert_eq!(s.mode, ["BUS"; 5]);
    assert_eq!(
        s.direction_id.as_deref().unwrap(),
        [None, Some(0), Some(0), Some(1), Some(1)]
    );
    assert_eq!(s.band, [3, 1, 2, 1, 2]);
    assert_eq!(s.band_start, [9 * H, 6 * H, 7 * H, 6 * H, 7 * H]);
    assert_eq!(s.band_end, [12 * H, 7 * H, 9 * H, 7 * H, 9 * H]);
    assert_eq!(s.trips, [3, 3, 2, 1, 3]);
    assert_eq!(
        s.first_departure,
        [10 * H, 6 * H, 7 * H, 6 * H + 35 * M, 7 * H + 5 * M]
    );
    assert_eq!(
        s.last_departure,
        [
            10 * H + 40 * M,
            6 * H + 40 * M,
            7 * H + 30 * M,
            6 * H + 35 * M,
            8 * H + 5 * M
        ]
    );
    assert_eq!(
        s.headway_mean,
        [Some(1200.0), Some(1200.0), Some(1800.0), None, Some(1800.0)]
    );
    assert_eq!(
        s.headway_max,
        [Some(1200), Some(1200), Some(1800), None, Some(2400)]
    );
    assert_eq!(
        s.running_time_median,
        [900.0, 1800.0, 1800.0, 1800.0, 1800.0]
    );
    assert_eq!(s.running_time_p10, [900.0, 1800.0, 1800.0, 1800.0, 1800.0]);
    // of 30, 30 and 34 minutes the 90th percentile is the third
    assert_eq!(s.running_time_p90, [900.0, 2040.0, 1800.0, 1800.0, 1800.0]);
    let of = [0usize, 1, 1, 2, 2];
    for (row, &p) in of.iter().enumerate() {
        let trips = f64::from(s.trips[row]);
        assert_eq!(s.distance[row], Some(length[p]));
        assert!(close(
            s.vehicle_km[row].unwrap(),
            trips * length[p] / 1000.0
        ));
        let speed = length[p] / s.running_time_median[row] * 3.6;
        assert!(close(s.speed_kmh[row].unwrap(), speed));
    }
    let hours = [45.0 / 60.0, 94.0 / 60.0, 1.0, 0.5, 1.5];
    for (a, b) in s.vehicle_hours.iter().zip(hours) {
        assert!(close(*a, b), "{a} {b}");
    }
    // R2 has one direction: twice 15 minutes and two layovers of 10; R1
    // has both in the two bands: 30 + 30 minutes and two layovers
    assert_eq!(
        s.cycle_time,
        [
            Some(3000.0),
            Some(4800.0),
            Some(4800.0),
            Some(4800.0),
            Some(4800.0)
        ]
    );
    assert_eq!(
        s.cycle_assumed,
        [
            Some(true),
            Some(false),
            Some(false),
            Some(false),
            Some(false)
        ]
    );
    // 3000 / 1200, 4800 / 1200, 4800 / 1800, no headway, 4800 / 1800
    assert_eq!(s.vehicles, [Some(3), Some(4), Some(3), None, Some(3)]);

    // without a layover the cycles are shorter
    let mut p = three_bands();
    p.layover = 0;
    let s0 = crate::transit_supply(&net, DATE, &p).unwrap();
    assert_eq!(s0.cycle_time[..2], [Some(1800.0), Some(3600.0)]);
    assert_eq!(s0.vehicles, [Some(2), Some(3), Some(2), None, Some(2)]);
}

#[test]
fn the_supply_by_route_by_pattern_and_of_the_whole_day() {
    let net = hand();
    let mut p = three_bands();
    p.by = SupplyBy::Route;
    let s = crate::transit_supply(&net, DATE, &p).unwrap();
    assert_eq!(s.route_id, ["R2", "R1", "R1"]);
    assert_eq!((s.direction_id.as_ref(), s.pattern.as_ref()), (None, None));
    assert_eq!(s.band, [3, 1, 2]);
    assert_eq!(s.trips, [3, 4, 5]);
    // 06:00, 06:20, 06:35, 06:40
    assert_eq!(s.headway_mean[1], Some(2400.0 / 3.0));
    assert_eq!(s.headway_max[1], Some(1200));
    assert_eq!(s.running_time_p90[1], 2040.0);
    assert_eq!(s.cycle_time, [None; 3]);
    assert_eq!(s.vehicles, [None; 3]);
    assert_eq!(s.cycle_assumed, [None; 3]);
    // two patterns of different lengths: the mean over the trips
    let d = crate::transit_supply(&net, DATE, &three_bands()).unwrap();
    let mean = (3.0 * d.distance[1].unwrap() + d.distance[3].unwrap()) / 4.0;
    assert!(close(s.distance[1].unwrap(), mean));
    let km = d.vehicle_km[1].unwrap() + d.vehicle_km[3].unwrap();
    assert!(close(s.vehicle_km[1].unwrap(), km));

    p.by = SupplyBy::Pattern;
    let s = crate::transit_supply(&net, DATE, &p).unwrap();
    assert_eq!(s.pattern.as_deref().unwrap(), [0, 1, 1, 2, 2]);
    assert_eq!(s.direction_id, None);
    assert_eq!(s.route_id, ["R2", "R1", "R1", "R1", "R1"]);
    assert_eq!(s.trips, [3, 3, 2, 1, 3]);
    // every cycle is twice the way: 2 * 30 minutes + 2 * 10
    assert_eq!(
        s.cycle_time,
        [
            Some(3000.0),
            Some(4800.0),
            Some(4800.0),
            Some(4800.0),
            Some(4800.0)
        ]
    );
    assert_eq!(s.cycle_assumed, [Some(true); 5]);
    assert_eq!(s.vehicles, [Some(3), Some(4), Some(3), None, Some(3)]);

    // the whole day in one band; Z1 does not run on the date
    let s = crate::transit_supply(&net, DATE, &SupplyParams::default()).unwrap();
    assert_eq!(s.band, [1, 1, 1]);
    assert_eq!((s.band_start[0], s.band_end[0]), (0, 86400));
    assert_eq!(s.trips, [3, 5, 4]);
    assert_eq!(s.running_time_median, [900.0, 1800.0, 1800.0]);
    // 30, 30, 30, 30 and 34 minutes: 5 * 0.9 is between the 4th and 5th
    assert_eq!(s.running_time_p90[1], 2040.0);
    // (07:30 - 06:00) / 4 and (08:05 - 06:35) / 3
    assert_eq!(s.headway_mean, [Some(1200.0), Some(1350.0), Some(1800.0)]);
    assert_eq!(s.vehicles, [Some(3), Some(4), Some(3)]);
    // on a Saturday only Z1 runs
    let s = crate::transit_supply(&net, 20190518, &SupplyParams::default()).unwrap();
    assert_eq!(
        (s.route_id.as_slice(), s.trips.as_slice()),
        (&["R1".to_string()][..], &[1][..])
    );
    assert_eq!(s.cycle_assumed, [Some(true)]);
    assert_eq!(s.vehicles, [None]);
    // and on a Sunday nothing
    let s = crate::transit_supply(&net, 20190519, &SupplyParams::default()).unwrap();
    assert!(s.trips.is_empty());

    // a band that holds a part of the trips leaves the others out
    let mut p = SupplyParams::default();
    p.time_bands = vec![(10 * H + 20 * M, 30 * H), (6 * H, 6 * H + 1)];
    let s = crate::transit_supply(&net, DATE, &p).unwrap();
    assert_eq!(s.band, [1, 2]);
    assert_eq!(s.trips, [2, 1]);
}

#[test]
fn the_vehicles_of_the_hand_made_feed() {
    let net = hand();
    let v = crate::transit_vehicles(&net, DATE, &VehiclesParams::default()).unwrap();
    let b = &v.blocks;
    // R2: the three departures of F1 end where none starts; R1: the block
    // X, then T2-U2, T3-U3 and T4-U4 (U3 takes the vehicle of T3, which
    // has waited at C since 07:14, before that of T4, there since 07:30)
    assert_eq!(b.vehicle, [1, 2, 3, 4, 4, 4, 5, 5, 6, 6, 7, 7]);
    assert_eq!(
        b.trip_id,
        ["F1", "F1", "F1", "T1", "U1", "T5", "T2", "U2", "T3", "U3", "T4", "U4"]
    );
    assert_eq!(b.order, [1, 1, 1, 1, 2, 3, 1, 2, 1, 2, 1, 2]);
    assert_eq!(b.route_id[..3], ["R2", "R2", "R2"]);
    assert!(b.route_id[3..].iter().all(|r| r == "R1"));
    let block: Vec<Option<&str>> = b.block_id.iter().map(|x| x.as_deref()).collect();
    assert_eq!(block[..3], [None; 3]);
    assert_eq!(block[3..6], [Some("X"); 3]);
    assert_eq!(block[6..], [None; 6]);
    assert_eq!(b.pattern, [0, 0, 0, 1, 2, 1, 1, 2, 1, 2, 1, 2]);
    assert_eq!(
        b.departure,
        [
            10 * H,
            10 * H + 20 * M,
            10 * H + 40 * M,
            6 * H,
            6 * H + 35 * M,
            7 * H + 30 * M,
            6 * H + 20 * M,
            7 * H + 5 * M,
            6 * H + 40 * M,
            7 * H + 45 * M,
            7 * H,
            8 * H + 5 * M
        ]
    );
    assert_eq!(
        b.arrival[..4],
        [
            10 * H + 15 * M,
            10 * H + 35 * M,
            10 * H + 55 * M,
            6 * H + 30 * M
        ]
    );
    assert_eq!(b.arrival[8], 7 * H + 14 * M);
    assert_eq!(
        b.from_stop_id[..5],
        ["hand:A", "hand:A", "hand:A", "hand:A", "hand:C"]
    );
    assert_eq!(
        b.to_stop_id[..5],
        ["hand:C", "hand:C", "hand:C", "hand:C", "hand:A"]
    );

    let s = &v.summary;
    let routes: Vec<Option<&str>> = s.route_id.iter().map(|x| x.as_deref()).collect();
    assert_eq!(routes, [Some("R2"), Some("R1"), None]);
    assert_eq!(s.trips, [3, 9, 12]);
    assert_eq!(s.vehicles, [3, 4, 7]);
    // R1: T2, U1 and T3 are under way from 06:40
    assert_eq!(s.peak_vehicles, [1, 3, 3]);
    assert_eq!(
        s.peak_time,
        [Some(10 * H), Some(6 * H + 40 * M), Some(6 * H + 40 * M)]
    );
    let hours = [0.75, 274.0 / 60.0, 0.75 + 274.0 / 60.0];
    // the block stands 5 + 25 minutes, the others 15, 31 and 35
    let standing = [0.0, 111.0 / 60.0, 111.0 / 60.0];
    for i in 0..3 {
        assert!(close(s.vehicle_hours[i], hours[i]));
        assert!(close(s.layover_hours[i], standing[i]));
    }

    // every 5 minutes from 06:00 to the last time before 10:55
    let n = (10 * H + 55 * M - 6 * H) / 300;
    let t = &v.in_service;
    assert_eq!(t.time.len(), 3 * n as usize);
    let at = |route: Option<&str>, time: i32| {
        (0..t.time.len())
            .find(|&i| t.route_id[i].as_deref() == route && t.time[i] == time)
            .map(|i| t.vehicles[i])
    };
    assert_eq!(at(Some("R1"), 6 * H), Some(1));
    assert_eq!(at(Some("R1"), 6 * H + 30 * M), Some(1)); // T1 has arrived
    assert_eq!(at(Some("R1"), 6 * H + 40 * M), Some(3));
    assert_eq!(at(Some("R1"), 8 * H + 35 * M), Some(0));
    assert_eq!(at(Some("R2"), 6 * H + 40 * M), Some(0));
    assert_eq!(at(Some("R2"), 10 * H + 15 * M), Some(0));
    assert_eq!(at(Some("R2"), 10 * H + 20 * M), Some(1));
    assert_eq!(at(None, 6 * H + 40 * M), Some(3));
    assert_eq!(at(None, 10 * H + 50 * M), Some(1));
    assert_eq!(at(None, 10 * H + 55 * M), None);

    // a layover of 20 minutes: T2 (at C 06:50) cannot run U2 (07:05), the
    // vehicles of T2 and T3 run U3 and U4, and T4's runs nothing more;
    // the block is as the feed has it
    let mut p = VehiclesParams::default();
    p.layover = 20 * M;
    let v = crate::transit_vehicles(&net, DATE, &p).unwrap();
    assert_eq!(v.summary.vehicles, [3, 5, 8]);
    let of = |trip: &str| {
        let i = v.blocks.trip_id.iter().position(|t| t == trip).unwrap();
        v.blocks.vehicle[i]
    };
    assert_eq!((of("T1"), of("U1"), of("T5")), (4, 4, 4));
    assert_eq!((of("U2"), of("U3"), of("U4")), (8, of("T2"), of("T3")));

    // with the two ends of R2 one place, one vehicle runs its departures
    let mut p = VehiclesParams::default();
    p.terminal_radius = 5000.0;
    let v = crate::transit_vehicles(&net, DATE, &p).unwrap();
    assert_eq!(v.summary.vehicles[0], 1);
    assert_eq!(v.blocks.order[..3], [1, 2, 3]);
    assert!(close(v.summary.layover_hours[0], 10.0 / 60.0));
    invariants(&net, DATE, &v);

    // a coarser grid starts at a multiple of the resolution
    let mut p = VehiclesParams::default();
    p.resolution = 7 * H;
    let v = crate::transit_vehicles(&net, DATE, &p).unwrap();
    assert_eq!(v.in_service.time, [0, 7 * H, 0, 7 * H, 0, 7 * H]);
    // at 07:00 U1, T3 and T4 are under way
    assert_eq!(v.in_service.vehicles, [0, 0, 0, 3, 0, 3]);
}

#[test]
fn what_is_refused() {
    let net = hand();
    let supply = |f: &dyn Fn(&mut SupplyParams)| {
        let mut p = SupplyParams::default();
        f(&mut p);
        match crate::transit_supply(&net, DATE, &p) {
            Err(RouteError::Invalid(m)) => m,
            other => panic!("{other:?}"),
        }
    };
    assert!(supply(&|p| p.layover = -1).contains("layover"));
    assert!(supply(&|p| p.time_bands = vec![(10, 10)]).contains("band 1 ends"));
    let m = supply(&|p| p.time_bands = vec![(20, 30), (0, 5), (4, 6)]);
    assert!(m.contains("bands 2 and 3 overlap"), "{m}");
    let vehicles = |f: &dyn Fn(&mut VehiclesParams)| {
        let mut p = VehiclesParams::default();
        f(&mut p);
        match crate::transit_vehicles(&net, DATE, &p) {
            Err(RouteError::Invalid(m)) => m,
            other => panic!("{other:?}"),
        }
    };
    assert!(vehicles(&|p| p.layover = -1).contains("layover"));
    assert!(vehicles(&|p| p.resolution = 0).contains("resolution"));
    assert!(vehicles(&|p| p.terminal_radius = f64::NAN).contains("terminal_radius"));
    assert!(vehicles(&|p| p.terminal_radius = -1.0).contains("terminal_radius"));
    for date in [0, 20190230] {
        assert!(crate::transit_supply(&net, date, &SupplyParams::default()).is_err());
        assert!(crate::transit_vehicles(&net, date, &VehiclesParams::default()).is_err());
    }
    // bands that touch do not overlap
    let mut p = SupplyParams::default();
    p.time_bands = vec![(7 * H, 8 * H), (6 * H, 7 * H)];
    let s = crate::transit_supply(&net, DATE, &p).unwrap();
    assert_eq!(s.band[1..3], [2, 1]);
}

#[test]
fn a_block_with_overlapping_trips_takes_two_vehicles() {
    let trip = |dep, arr, block: Option<&str>| crate::transit::layer::TripSchedule {
        trip_id: format!("t{dep}"),
        direction_id: None,
        block_id: block.map(str::to_string),
        service: 1, // WK, after SA
        arrivals: vec![dep, arr],
        departures: vec![dep, arr],
        frequencies: vec![],
    };
    let (street, mut layer) = hand_parts();
    // the trips of pattern 1 (R1 A-B-C has three stops; times of two will
    // do for the ends) made anew: two of a block overlap, a third follows
    layer.patterns[1].trips = vec![
        trip(100, 200, Some("B")),
        trip(150, 250, Some("B")),
        trip(200, 300, Some("B")),
    ]
    .into();
    layer.patterns[2].trips.clear();
    let net = Network::new(street, layer);
    let v = crate::transit_vehicles(&net, DATE, &VehiclesParams::default()).unwrap();
    let r1: Vec<usize> = (0..v.blocks.vehicle.len())
        .filter(|&i| v.blocks.route_id[i] == "R1")
        .collect();
    let vehicles: Vec<u32> = r1.iter().map(|&i| v.blocks.vehicle[i]).collect();
    assert_eq!(vehicles, [4, 4, 5]);
    assert_eq!(v.blocks.departure[r1[1]], 200);
    assert!(r1
        .iter()
        .all(|&i| v.blocks.block_id[i].as_deref() == Some("B")));
    invariants(&net, DATE, &v);
}

/// What holds of the vehicles of any network: every trip of the day in
/// one vehicle, no vehicle on two trips at once, chained trips linked at
/// a stop, the sums of the summary, the peak within the vehicles and the
/// times in service adding up to the hours on trips within the resolution.
fn invariants(net: &Network, date: u32, v: &TransitVehicles) {
    let layer = net.layer();
    let day = day_trips(layer, date).unwrap();
    let b = &v.blocks;
    assert_eq!(b.vehicle.len(), day.len());
    // the same trips: (pattern, trip_id, departure, arrival), sorted
    let mut want: Vec<(u32, &str, i32, i32)> = day
        .iter()
        .map(|t| {
            let trip = &layer.patterns[t.pattern as usize].trips[t.trip as usize];
            (t.pattern, trip.trip_id.as_str(), t.dep, t.arr)
        })
        .collect();
    let mut got: Vec<(u32, &str, i32, i32)> = (0..b.vehicle.len())
        .map(|i| {
            (
                b.pattern[i],
                b.trip_id[i].as_str(),
                b.departure[i],
                b.arrival[i],
            )
        })
        .collect();
    want.sort_unstable();
    got.sort_unstable();
    assert!(
        want == got,
        "the trips of the vehicles are not those of the day"
    );

    let (mut running, mut standing) = (0i64, 0i64);
    for i in 0..b.vehicle.len() {
        running += i64::from(b.arrival[i] - b.departure[i]);
        if i == 0 || b.vehicle[i] != b.vehicle[i - 1] {
            assert_eq!(b.order[i], 1);
            assert!(i == 0 || b.vehicle[i] == b.vehicle[i - 1] + 1);
            continue;
        }
        assert_eq!(b.order[i], b.order[i - 1] + 1);
        assert_eq!(b.route_id[i], b.route_id[i - 1]);
        assert_eq!(b.block_id[i], b.block_id[i - 1]);
        assert!(
            b.departure[i] >= b.arrival[i - 1],
            "vehicle {}",
            b.vehicle[i]
        );
        standing += i64::from(b.departure[i] - b.arrival[i - 1]);
    }
    let s = &v.summary;
    let total = s.route_id.len() - 1;
    assert_eq!(s.route_id[total], None);
    assert_eq!(s.trips[total] as usize, day.len());
    assert_eq!(s.vehicles[total], b.vehicle.last().copied().unwrap_or(0));
    assert_eq!(s.trips[..total].iter().sum::<u32>(), s.trips[total]);
    assert_eq!(s.vehicles[..total].iter().sum::<u32>(), s.vehicles[total]);
    assert!(close(s.vehicle_hours[total], running as f64 / 3600.0));
    assert!(close(s.layover_hours[total], standing as f64 / 3600.0));
    assert!(close(
        s.vehicle_hours[..total].iter().sum::<f64>(),
        s.vehicle_hours[total]
    ));
    for r in 0..=total {
        assert!(
            s.peak_vehicles[r] <= s.vehicles[r],
            "route {:?}",
            s.route_id[r]
        );
    }

    // in service: the same times for every route, the routes adding up to
    // the total, never above the peak, and their integral within one step
    // per trip of the hours on trips
    let t = &v.in_service;
    let n = t.time.len() / (total + 1);
    assert_eq!(t.time.len(), n * (total + 1));
    let res = if n > 1 { t.time[1] - t.time[0] } else { 0 };
    let mut sum = vec![0u32; n];
    for r in 0..=total {
        let rows = r * n..(r + 1) * n;
        assert!(t.route_id[rows.clone()].iter().all(|x| *x == s.route_id[r]));
        assert_eq!(t.time[rows.clone()], t.time[..n]);
        let most = t.vehicles[rows.clone()].iter().max().copied().unwrap_or(0);
        assert!(most <= s.peak_vehicles[r]);
        if r < total {
            for (k, i) in rows.enumerate() {
                sum[k] += t.vehicles[i];
            }
        } else {
            assert_eq!(t.vehicles[rows.clone()], sum[..]);
            let integral: i64 = sum.iter().map(|&x| i64::from(x)).sum::<i64>() * i64::from(res);
            if n > 1 {
                assert!(
                    (integral - running).abs() <= i64::from(res) * day.len() as i64,
                    "{integral} {running}"
                );
            }
        }
    }
}

/// What holds of the supply of any network, by any grouping, with bands
/// that cover the day: every trip in one row, and the hours of the trips.
fn supply_adds_up(net: &Network, date: u32) -> (u32, f64, Option<f64>) {
    let layer = net.layer();
    let day = day_trips(layer, date).unwrap();
    // from the tables of the patterns: the times of each trip at its
    // first and last stop, and the departures of the frequency trips
    let pat = transit_patterns(net, true).unwrap();
    let st = pat.stop_times.as_ref().unwrap();
    let active = layer.active_services(date, weekday(date));
    let service: std::collections::HashMap<&str, usize> = layer
        .service_ids
        .iter()
        .enumerate()
        .map(|(i, s)| (s.as_str(), i))
        .collect();
    let mut seconds = 0i64;
    let mut trips = 0u32;
    let (mut row, mut freq) = (0usize, 0usize);
    for i in 0..pat.trips.trip_id.len() {
        let key = (&pat.trips.trip_id[i], pat.trips.pattern[i]);
        let first = row;
        while row < st.trip_id.len() && (&st.trip_id[row], st.pattern[row]) == key {
            row += 1;
        }
        let running = i64::from(st.arrival[row - 1] - st.departure[first]);
        let mut departures = 0i64;
        let f = &pat.frequencies;
        while freq < f.trip_id.len() && (&f.trip_id[freq], f.pattern[freq]) == key {
            let (mut at, end) = (f.start[freq], f.end[freq]);
            while at < end {
                departures += 1;
                at += f.headway[freq];
            }
            freq += 1;
        }
        if !pat.trips.frequency[i] {
            departures = 1;
        }
        // feeds of one network can share service ids: the layer decides
        let runs = if layer.feed_ids.len() == 1 {
            active[service[pat.trips.service_id[i].as_str()]]
        } else {
            let p = pat.trips.pattern[i] as usize;
            let t = layer.patterns[p]
                .trips
                .iter()
                .find(|t| t.trip_id == pat.trips.trip_id[i])
                .unwrap();
            active[t.service as usize]
        };
        if runs {
            seconds += running * departures;
            trips += departures as u32;
        }
    }
    assert_eq!(trips as usize, day.len());
    assert!(trips > 0, "no service on {date}");

    let mut km: Option<f64> = None;
    for by in [SupplyBy::RouteDirection, SupplyBy::Route, SupplyBy::Pattern] {
        for bands in [
            vec![],
            vec![(-H, 9 * H), (9 * H, 16 * H), (16 * H, 200 * H)],
        ] {
            let mut p = SupplyParams::default();
            p.by = by;
            p.time_bands = bands;
            let s = crate::transit_supply(net, date, &p).unwrap();
            assert_eq!(s.trips.iter().sum::<u32>(), trips, "{by:?}");
            let hours: f64 = s.vehicle_hours.iter().sum();
            assert!(close(hours, seconds as f64 / 3600.0), "{by:?} {hours}");
            let total: Option<f64> = s.vehicle_km.iter().copied().sum();
            if let (Some(a), Some(b)) = (km, total) {
                assert!((a - b).abs() <= 1e-6 * b, "{by:?} {a} {b}");
            }
            km = km.or(total);
            let n = s.trips.len();
            for col in [
                s.route_id.len(),
                s.band.len(),
                s.vehicles.len(),
                s.cycle_time.len(),
            ] {
                assert_eq!(col, n);
            }
            for i in 0..n {
                assert!(s.running_time_p10[i] <= s.running_time_median[i]);
                assert!(s.running_time_median[i] <= s.running_time_p90[i]);
                assert!(s.band_start[i] <= s.first_departure[i]);
                assert!(s.last_departure[i] < s.band_end[i]);
                assert_eq!(s.headway_mean[i].is_some(), s.trips[i] > 1);
                if let (Some(mean), Some(max)) = (s.headway_mean[i], s.headway_max[i]) {
                    assert!(mean <= f64::from(max));
                }
                if let (Some(c), Some(h), Some(v)) =
                    (s.cycle_time[i], s.headway_mean[i], s.vehicles[i])
                {
                    assert!((f64::from(v) - (c / h).ceil()).abs() <= 1.0);
                    assert!(f64::from(v) >= c / h - 1e-9 && f64::from(v) < c / h + 1.0 + 1e-9);
                }
            }
        }
    }
    (trips, seconds as f64 / 3600.0, km)
}

fn sample_checks(net: &Network, name: &str) {
    let (trips, hours, km) = supply_adds_up(net, DATE);
    let v = crate::transit_vehicles(net, DATE, &VehiclesParams::default()).unwrap();
    invariants(net, DATE, &v);
    let mut p = VehiclesParams::default();
    p.terminal_radius = 300.0;
    p.layover = 120;
    p.resolution = 60;
    let near = crate::transit_vehicles(net, DATE, &p).unwrap();
    invariants(net, DATE, &near);
    let s = &v.summary;
    let all = s.route_id.len() - 1;
    assert_eq!(s.trips[all], trips);
    assert!(close(s.vehicle_hours[all], hours));
    // straight to stderr: libtest holds back what a passing test prints
    use std::io::Write as _;
    let line = format!(
        "{name} on {DATE}: {all} routes, {trips} trips, {} vehicles ({} with terminals within \
         300 m and a layover of 120 s), peak {} at {:?} s, {hours:.2} vehicle-hours, \
         {:.2} layover hours, vehicle-km {km:?}\n",
        s.vehicles[all],
        near.summary.vehicles[all],
        s.peak_vehicles[all],
        s.peak_time[all],
        s.layover_hours[all],
    );
    let _ = std::io::stderr().write_all(line.as_bytes());
}

#[test]
fn the_tables_of_the_frequency_sample_add_up() {
    let Some(spo) = crate::sample_data::spo() else {
        return;
    };
    let net = crate::build_from_dir(spo, &crate::BuildOptions::default()).unwrap();
    let pat = transit_patterns(&net, false).unwrap();
    assert!(!pat.frequencies.trip_id.is_empty());
    assert!(pat.frequencies.headway.iter().all(|&h| h > 0));
    sample_checks(&net, "spo");
    // a saved network gives the same tables
    let back = Network::from_bytes(&net.to_bytes()).unwrap();
    let p = VehiclesParams::default();
    assert!(crate::transit_vehicles(&net, DATE, &p) == crate::transit_vehicles(&back, DATE, &p));
    let p = SupplyParams::default();
    assert!(crate::transit_supply(&net, DATE, &p) == crate::transit_supply(&back, DATE, &p));
}

#[test]
fn the_tables_of_the_scheduled_sample_add_up() {
    let Some(poa) = crate::sample_data::poa() else {
        return;
    };
    let net = crate::build_from_dir(poa, &crate::BuildOptions::default()).unwrap();
    assert!(transit_patterns(&net, false)
        .unwrap()
        .frequencies
        .trip_id
        .is_empty());
    sample_checks(&net, "poa");
}

/// The routes with trips without `direction_id` are counted by route and
/// direction, and only there; the note says how many.
#[test]
fn the_routes_without_direction_are_counted() {
    let net = hand();
    // R2 has one trip, without direction; R1 has both directions
    for p in [SupplyParams::default(), three_bands()] {
        let s = crate::transit_supply(&net, DATE, &p).unwrap();
        assert_eq!(s.routes_without_direction, 1);
        let note = s.direction_note().unwrap();
        assert!(
            note.starts_with("1 route of the result has trips without direction_id. Its row "),
            "{note}"
        );
        for by in [SupplyBy::Route, SupplyBy::Pattern] {
            let mut q = p.clone();
            q.by = by;
            let other = crate::transit_supply(&net, DATE, &q).unwrap();
            assert_eq!(other.routes_without_direction, 0);
            assert_eq!(other.direction_note(), None);
        }
    }
    // bands that leave the trips of R2 out: every route of the result has
    // its directions
    let mut p = SupplyParams::default();
    p.time_bands = vec![(6 * H, 7 * H), (7 * H, 9 * H)];
    let s = crate::transit_supply(&net, DATE, &p).unwrap();
    assert!(!s.route_id.is_empty() && !s.route_id.iter().any(|r| r == "R2"));
    assert_eq!(s.routes_without_direction, 0);
    assert_eq!(s.direction_note(), None);
    // a date without service, and no public transport
    let s = crate::transit_supply(&net, 20190512, &SupplyParams::default()).unwrap();
    assert_eq!((s.trips.len(), s.direction_note()), (0, None));
}

/// On the frequency sample every route has directions; in Porto Alegre
/// the feed of the Trensurb has none, and its route is the one counted,
/// with one row per band where there would be two.
#[test]
fn the_routes_without_direction_of_the_samples() {
    let p = SupplyParams::default();
    if let Some(spo) = crate::sample_data::spo() {
        let net = crate::build_from_dir(spo, &crate::BuildOptions::default()).unwrap();
        let s = crate::transit_supply(&net, DATE, &p).unwrap();
        assert!(s.direction_id.as_ref().unwrap().iter().all(Option::is_some));
        assert_eq!(s.direction_note(), None);
    }
    let Some(poa) = crate::sample_data::poa() else {
        return;
    };
    let net = crate::build_from_dir(poa, &crate::BuildOptions::default()).unwrap();
    let s = crate::transit_supply(&net, DATE, &p).unwrap();
    let d = s.direction_id.as_ref().unwrap();
    let mut without: Vec<&str> = (0..d.len())
        .filter(|&k| d[k].is_none())
        .map(|k| s.route_id[k].as_str())
        .collect();
    without.dedup();
    assert!(!without.is_empty());
    assert_eq!(s.routes_without_direction, without.len());
    let note = s.direction_note().unwrap();
    assert!(
        note.starts_with(&format!("{} route", without.len())),
        "{note}"
    );
    // those rows are marked as assuming the way back
    assert!((0..d.len()).all(|k| d[k].is_some() || s.cycle_assumed[k] == Some(true)));
    use std::io::Write as _;
    let line = format!("poa on {DATE}: {without:?}: {note}\n");
    let _ = std::io::stderr().write_all(line.as_bytes());
}

#[test]
fn no_public_transport_no_rows() {
    let street = network_from_extract(jittered_grid(&mut Rng(7), 8, -30.0, -51.2, 0.002));
    let net = Network::new(street, TransitLayer::default());
    let s = crate::transit_supply(&net, DATE, &SupplyParams::default()).unwrap();
    assert!(s.trips.is_empty() && s.direction_id == Some(vec![]));
    let v = crate::transit_vehicles(&net, DATE, &VehiclesParams::default()).unwrap();
    assert!(v == TransitVehicles::default());
    assert!(transit_patterns(&net, true)
        .unwrap()
        .frequencies
        .trip_id
        .is_empty());
}

/// The fewest vehicles of any chaining: each trip in turn starts a
/// vehicle or follows the last trip of one that it can follow.
fn fewest(trips: &[Link], layover: i32, at: usize, last: &mut Vec<usize>, best: &mut usize) {
    if last.len() >= *best {
        return;
    }
    if at == trips.len() {
        *best = last.len();
        return;
    }
    for v in 0..last.len() {
        let before = trips[last[v]];
        if before.to == trips[at].from && before.arr + layover <= trips[at].dep {
            let kept = std::mem::replace(&mut last[v], at);
            fewest(trips, layover, at + 1, last, best);
            last[v] = kept;
        }
    }
    last.push(at);
    fewest(trips, layover, at + 1, last, best);
    last.pop();
}

#[test]
fn the_chaining_uses_the_fewest_vehicles() {
    let mut seed = 12345u64;
    let mut next = |below: u64| {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (seed >> 33) % below
    };
    let mut chained = 0;
    for case in 0..20_000 {
        let n = 1 + next(9) as usize;
        let places = 1 + next(3) as u32;
        let layover = next(4) as i32;
        let span = 4 + next(20);
        let mut trips: Vec<Link> = (0..n)
            .map(|_| {
                let dep = next(span) as i32;
                Link {
                    dep,
                    arr: dep + next(7) as i32,
                    from: next(u64::from(places)) as u32,
                    to: next(u64::from(places)) as u32,
                }
            })
            .collect();
        trips.sort_by_key(|t| t.dep);
        let vehicle = chain(&trips, layover);
        let used = vehicle.iter().max().map_or(0, |&v| v as usize + 1);
        // numbered as they are first used, and each chain is one
        let mut last: Vec<Option<usize>> = vec![None; used];
        for (i, &v) in vehicle.iter().enumerate() {
            match last[v as usize] {
                None => assert!(last[..v as usize].iter().all(Option::is_some)),
                Some(j) => {
                    assert_eq!(trips[j].to, trips[i].from, "case {case}");
                    assert!(trips[j].arr + layover <= trips[i].dep, "case {case}");
                }
            }
            last[v as usize] = Some(i);
        }
        let mut best = n + 1;
        fewest(&trips, layover, 0, &mut Vec::new(), &mut best);
        assert_eq!(used, best, "case {case}: {trips:?} layover {layover}");
        chained += n - used;
    }
    assert!(chained > 10_000, "{chained}");
}

#[test]
fn quantiles_without_interpolation() {
    let q = |v: &[i32], num, den| quantile_twice(v, num, den) as f64 / 2.0;
    assert_eq!(q(&[7], 1, 2), 7.0);
    assert_eq!(q(&[7], 1, 10), 7.0);
    assert_eq!(q(&[1, 2], 1, 2), 1.5);
    assert_eq!(q(&[1, 2, 4], 1, 2), 2.0);
    let ten: Vec<i32> = (1..=10).collect();
    // 10 * 0.1 is the first: its mean with the second
    assert_eq!(q(&ten, 1, 10), 1.5);
    assert_eq!(q(&ten, 1, 2), 5.5);
    assert_eq!(q(&ten, 9, 10), 9.5);
    let eleven: Vec<i32> = (1..=11).collect();
    assert_eq!(q(&eleven, 1, 10), 2.0);
    assert_eq!(q(&eleven, 9, 10), 10.0);
    // 30 * 0.1 = 3 in whole numbers, whatever 30 * 0.1 is in floating point
    let thirty: Vec<i32> = (1..=30).collect();
    assert_eq!(q(&thirty, 1, 10), 3.5);
    assert_eq!(q(&thirty, 9, 10), 27.5);
}
