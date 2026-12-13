//! The assignment on feeds small enough to know every number by hand,
//! against the functions it reduces to (the expanded matrix minute by
//! minute, the itineraries of a single departure), and the sums that have
//! to hold on the sample networks.

// the parameters are set as a caller outside the crate has to set them
#![allow(clippy::field_reassign_with_default)]

use super::*;
use crate::street::build::network_from_extract;
use crate::street::link::tests::{jittered_grid, Rng};
use crate::transit::layer::FeedCheck;
use crate::{
    assign_demand, detailed_itineraries, expanded_travel_time_matrix, transit_patterns,
    ItineraryParams, Network, TransitPatterns,
};
use std::borrow::Cow;
use std::collections::BTreeMap;

const H: i32 = 3600;
const M: i32 = 60;
const DATE: u32 = 20190513;

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9 * a.abs().max(b.abs()).max(1.0)
}

fn close_opt(a: Option<f64>, b: Option<f64>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => close(a, b),
        (None, None) => true,
        _ => false,
    }
}

fn hms(s: i32) -> String {
    format!("{:02}:{:02}:{:02}", s / H, s / M % 60, s % 60)
}

/// Points, `(lat, lon)`.
type Points = Vec<(f64, f64)>;

const LAT0: f64 = -30.0;
const LON0: f64 = -51.2;
const STEP: f64 = 0.002;

/// A place of the grid of the hand-made networks, `(lat, lon)`.
fn at(row: f64, col: f64) -> (f64, f64) {
    (LAT0 + row * STEP, LON0 + col * STEP)
}

/// A network of a 12 x 12 grid of streets (blocks of some 220 m) and one
/// feed with stops A, B, C and D, each 880 m or more from the others.
fn grid_network(routes: &str, trips: &str, times: &str, frequencies: Option<&str>) -> Network {
    use crate::gtfs::zip::tests::make_zip;
    let mut street = network_from_extract(jittered_grid(&mut Rng(11), 12, LAT0, LON0, STEP));
    let stop = |name: &str, (lat, lon): (f64, f64)| format!("{name},{lat},{lon}\n");
    let stops = format!(
        "stop_id,stop_lat,stop_lon\n{}{}{}{}",
        stop("A", at(1.0, 1.0)),
        stop("B", at(1.0, 5.0)),
        stop("C", at(1.0, 9.0)),
        stop("D", at(9.0, 9.0)),
    );
    let mut files: Vec<(&str, Vec<u8>)> = vec![
        (
            "agency.txt",
            b"agency_id,agency_name,agency_url,agency_timezone\nAG,Agency,http://a,America/Recife\n"
                .to_vec(),
        ),
        ("stops.txt", stops.into_bytes()),
        ("routes.txt", routes.as_bytes().to_vec()),
        ("trips.txt", trips.as_bytes().to_vec()),
        ("stop_times.txt", times.as_bytes().to_vec()),
        (
            "calendar.txt",
            b"service_id,monday,tuesday,wednesday,thursday,friday,saturday,sunday,start_date,end_date\n\
WK,1,1,1,1,1,0,0,20190101,20191231\n"
                .to_vec(),
        ),
    ];
    if let Some(f) = frequencies {
        files.push(("frequencies.txt", f.as_bytes().to_vec()));
    }
    let files: Vec<(&str, &[u8])> = files.iter().map(|(n, b)| (*n, b.as_slice())).collect();
    let zip = make_zip(&files, true);
    let feed = Ok((std::path::PathBuf::from("dir/hand.zip"), Cow::Owned(zip)));
    let mut layer = TransitLayer::from_feeds([feed], Default::default(), FeedCheck::None).unwrap();
    layer.link_stops(&mut street);
    assert_eq!(layer.n_linked_stops(), 4);
    Network::new(street, layer)
}

/// Three routes by timetable. `R1` (direction 0) runs A-B-C in 5 + 5
/// minutes, leaving A at 08:10 and 08:30. `RX` (no direction) runs A-C in
/// 6 minutes, leaving at 08:24. `R2` (direction 1) runs B-C-D in 5 + 10
/// minutes, leaving B at 08:27 and 08:47: it shares B-C with `R1`.
fn hand() -> Network {
    let mut times = String::from("trip_id,arrival_time,departure_time,stop_id,stop_sequence\n");
    let mut trip = |id: &str, calls: &[(&str, i32)]| {
        for (k, (s, t)) in calls.iter().enumerate() {
            times += &format!("{id},{},{},{s},{}\n", hms(*t), hms(*t), k + 1);
        }
    };
    for (id, dep) in [("a1", 8 * H + 10 * M), ("a2", 8 * H + 30 * M)] {
        trip(id, &[("A", dep), ("B", dep + 5 * M), ("C", dep + 10 * M)]);
    }
    trip("x1", &[("A", 8 * H + 24 * M), ("C", 8 * H + 30 * M)]);
    for (id, dep) in [("b1", 8 * H + 27 * M), ("b2", 8 * H + 47 * M)] {
        trip(id, &[("B", dep), ("C", dep + 5 * M), ("D", dep + 15 * M)]);
    }
    grid_network(
        "route_id,agency_id,route_short_name,route_long_name,route_type\n\
R1,AG,1,One,3\nRX,AG,X,Express,3\nR2,AG,2,Two,3\n",
        "route_id,service_id,trip_id,direction_id\n\
R1,WK,a1,0\nR1,WK,a2,0\nRX,WK,x1,\nR2,WK,b1,1\nR2,WK,b2,1\n",
        &times,
        None,
    )
}

/// The points of the hand-made networks: origins near A and near B,
/// destinations near C, near D, a block from the origin near B, and in a
/// corner no stop is within reach of.
fn hand_points() -> (Points, Points) {
    (
        vec![at(1.2, 1.3), at(1.3, 4.8)],
        vec![at(1.2, 8.8), at(8.8, 9.2), at(2.2, 4.8), at(11.0, 0.0)],
    )
}

fn hand_params() -> AssignParams {
    let mut p = AssignParams::default();
    p.date = DATE;
    p.departure_time = 8 * H;
    p.time_window = 20;
    p.max_walk_time = 10;
    p.max_trip_duration = 60;
    p.n_threads = 1;
    p
}

fn choices(
    net: &Network,
    o: &[(f64, f64)],
    d: &[(f64, f64)],
    demand: &[(u32, u32, f64)],
    p: &AssignParams,
) -> Vec<(u32, u32, MinuteChoice)> {
    let (layer, data) = net.transit_parts().unwrap();
    minute_choices(net.street(), layer, data, o, d, demand, p).unwrap()
}

/// The tables added up one departure minute at a time from the trips the
/// assignment says it loaded, with the stops of each ride read from the
/// tables of `transit_patterns()`.
#[derive(Default)]
struct Brute {
    /// `(pattern, stop_sequence)` -> load.
    segments: BTreeMap<(u32, u32), f64>,
    /// stop id -> boardings, alightings, transfers in, first boardings.
    stops: BTreeMap<String, [f64; 4]>,
    /// `(route id, direction)` -> boardings, passenger-hours, passenger-km.
    routes: BTreeMap<(String, Option<u8>), [f64; 3]>,
    /// demand row -> assigned, direct, unassigned, then the sums of total,
    /// rides, wait, street and ride seconds of the assigned minutes, and
    /// their number.
    pairs: BTreeMap<u32, [f64; 9]>,
}

/// One ride as the brute-force sums read it: pattern, positions from 1,
/// seconds on board.
type BruteRide = (u32, u32, u32, i32);

impl Brute {
    /// Add `share` passengers on `rides` (none: `status` 1 direct, 2
    /// unassigned) with those seconds in all, waiting and on the streets.
    #[allow(clippy::too_many_arguments)]
    fn add(
        &mut self,
        pat: &TransitPatterns,
        first_row: &[usize],
        row: u32,
        share: f64,
        status: usize,
        rides: &[BruteRide],
        (total, wait, street): (i32, i32, i32),
    ) {
        let pr = self.pairs.entry(row).or_insert([0.0; 9]);
        pr[status] += share;
        if status != 0 {
            return;
        }
        pr[3] += f64::from(total);
        pr[4] += rides.len() as f64;
        pr[5] += f64::from(wait);
        pr[6] += f64::from(street);
        pr[7] += rides.iter().map(|r| f64::from(r.3)).sum::<f64>();
        pr[8] += 1.0;
        for (k, &(p, board, alight, secs)) in rides.iter().enumerate() {
            let base = first_row[p as usize];
            let stop = |seq: u32| pat.pattern_stops.stop_id[base + seq as usize - 1].clone();
            let dist = |seq: u32| pat.pattern_stops.shape_dist[base + seq as usize - 1];
            let b = self.stops.entry(stop(board)).or_insert([0.0; 4]);
            b[0] += share;
            b[if k == 0 { 3 } else { 2 }] += share;
            self.stops.entry(stop(alight)).or_insert([0.0; 4])[1] += share;
            let route = (
                pat.patterns.route_id[p as usize].clone(),
                pat.patterns.direction_id[p as usize],
            );
            let r = self.routes.entry(route).or_insert([0.0; 3]);
            r[0] += share;
            r[1] += share * f64::from(secs) / 3600.0;
            for seq in board..alight {
                *self.segments.entry((p, seq)).or_insert(0.0) += share;
                match (dist(seq), dist(seq + 1)) {
                    (Some(a), Some(b)) => r[2] += share * (b - a) / 1000.0,
                    _ => r[2] = f64::NAN,
                }
            }
        }
    }

    /// Compare with the tables of the assignment, value by value.
    /// `street_times`: also the means of the times that hold a street leg.
    fn check(&self, t: &DemandAssignment, demand: &[(u32, u32, f64)], street_times: bool) {
        let seg = &t.segments;
        assert_eq!(seg.load.len(), self.segments.len(), "segments");
        for (k, (&(p, seq), &load)) in self.segments.iter().enumerate() {
            assert_eq!((seg.pattern[k], seg.stop_sequence[k]), (p, seq));
            assert!(close(seg.load[k], load), "load of {p} {seq}");
        }
        assert_eq!(t.stops.stop_id.len(), self.stops.len(), "stops");
        for (k, id) in t.stops.stop_id.iter().enumerate() {
            let s = self.stops.get(id).unwrap_or_else(|| panic!("stop {id}"));
            let got = [
                t.stops.boardings[k],
                t.stops.alightings[k],
                t.stops.transfers_in[k],
                t.stops.first_boardings[k],
            ];
            assert!(
                (0..4).all(|i| close(got[i], s[i])),
                "stop {id}: {got:?} {s:?}"
            );
        }
        assert_eq!(t.routes.route_id.len(), self.routes.len(), "routes");
        for (k, id) in t.routes.route_id.iter().enumerate() {
            let key = (id.clone(), t.routes.direction_id[k]);
            let r = self.routes.get(&key).unwrap_or_else(|| panic!("{key:?}"));
            assert!(close(t.routes.boardings[k], r[0]), "{key:?}");
            assert!(close(t.routes.passenger_hours[k], r[1]), "{key:?}");
            match t.routes.passenger_km[k] {
                Some(km) => assert!(close(km, r[2]), "{key:?}: {km} {}", r[2]),
                None => assert!(r[2].is_nan(), "{key:?}"),
            }
            // the largest load between two stops, the patterns of the row
            // added up
            let mut by_stops: BTreeMap<(&str, &str), f64> = BTreeMap::new();
            for j in 0..seg.load.len() {
                if (seg.route_id[j].as_str(), seg.direction_id[j]) == (id.as_str(), key.1) {
                    *by_stops
                        .entry((&seg.from_stop_id[j], &seg.to_stop_id[j]))
                        .or_insert(0.0) += seg.load[j];
                }
            }
            let max = by_stops.values().copied().fold(0.0, f64::max);
            assert!(close(t.routes.max_load[k], max), "{key:?}");
            let at = (
                t.routes.max_load_from_stop_id[k].as_str(),
                t.routes.max_load_to_stop_id[k].as_str(),
            );
            assert!(close(by_stops[&at], max), "{key:?}");
        }
        let pr = &t.pairs;
        assert_eq!(pr.trips.len(), demand.len());
        for (row, &(o, d, trips)) in demand.iter().enumerate() {
            assert_eq!((pr.origin[row], pr.destination[row]), (o, d));
            assert_eq!(pr.trips[row], trips);
            let zero = [0.0; 9];
            let b = self.pairs.get(&(row as u32)).unwrap_or(&zero);
            assert!(close(pr.assigned[row], b[0]), "row {row}");
            assert!(close(pr.direct[row], b[1]), "row {row}");
            assert!(close(pr.unassigned[row], b[2]), "row {row}");
            let mean = |sum: f64, per: f64| (b[8] > 0.0).then(|| sum / b[8] / per);
            assert!(close_opt(pr.rides[row], mean(b[4], 1.0)), "row {row}");
            assert!(close_opt(pr.wait_time[row], mean(b[5], 60.0)), "row {row}");
            if street_times {
                assert!(
                    close_opt(pr.travel_time[row], mean(b[3], 60.0)),
                    "row {row}"
                );
                assert!(close_opt(pr.walk_time[row], mean(b[6], 60.0)), "row {row}");
            }
            assert!(close_opt(pr.ride_time[row], mean(b[7], 60.0)), "row {row}");
        }
    }
}

/// Per pattern, its first row in `pattern_stops`.
fn first_rows(pat: &TransitPatterns) -> Vec<usize> {
    let mut first = vec![usize::MAX; pat.patterns.pattern.len()];
    for (row, &p) in pat.pattern_stops.pattern.iter().enumerate().rev() {
        first[p as usize] = row;
    }
    first
}

/// The tables added up from the assignment's own account of each minute.
fn brute_of_choices(
    net: &Network,
    demand: &[(u32, u32, f64)],
    time_window: i32,
    trace: &[(u32, u32, MinuteChoice)],
) -> Brute {
    let pat = transit_patterns(net, false).unwrap();
    let first = first_rows(&pat);
    let mut b = Brute::default();
    for (row, _, c) in trace {
        let share = demand[*row as usize].2 / f64::from(time_window);
        match c {
            MinuteChoice::Unassigned => b.add(&pat, &first, *row, share, 2, &[], (0, 0, 0)),
            MinuteChoice::Direct => b.add(&pat, &first, *row, share, 1, &[], (0, 0, 0)),
            MinuteChoice::Transit {
                access,
                wait,
                transfer,
                egress,
                total,
                rides,
                ..
            } => {
                let rides: Vec<BruteRide> = rides
                    .iter()
                    .map(|r| (r.pattern, r.board_pos + 1, r.alight_pos + 1, r.ride_time))
                    .collect();
                let times = (*total, *wait, access + transfer + egress);
                b.add(&pat, &first, *row, share, 0, &rides, times);
            }
        }
    }
    b
}

/// The sums that hold on any assignment.
fn check_conservation(t: &DemandAssignment) {
    let pr = &t.pairs;
    let mut assigned = 0.0;
    let mut rides = 0.0;
    for k in 0..pr.trips.len() {
        let sum = pr.assigned[k] + pr.direct[k] + pr.unassigned[k];
        assert!(
            close(sum, pr.trips[k]),
            "pair {k}: {sum} of {}",
            pr.trips[k]
        );
        assert!(pr.assigned[k] >= 0.0 && pr.direct[k] >= 0.0 && pr.unassigned[k] >= 0.0);
        assert_eq!(pr.travel_time[k].is_some(), pr.assigned[k] > 0.0);
        assigned += pr.assigned[k];
        if let (Some(total), Some(n), Some(wait), Some(walk), Some(ride)) = (
            pr.travel_time[k],
            pr.rides[k],
            pr.wait_time[k],
            pr.walk_time[k],
            pr.ride_time[k],
        ) {
            rides += pr.assigned[k] * n;
            assert!(n >= 1.0);
            assert!(close(total, wait + walk + ride), "pair {k}");
        }
    }
    let st = &t.stops;
    let sum = |v: &[f64]| v.iter().sum::<f64>();
    let scale = assigned.max(1.0);
    let near = |a: f64, b: f64| (a - b).abs() <= 1e-9 * scale;
    assert!(near(sum(&st.first_boardings), assigned), "first boardings");
    assert!(near(sum(&st.boardings), rides), "boardings and rides");
    assert!(near(sum(&st.boardings), sum(&st.alightings)));
    assert!(near(sum(&st.boardings), sum(&t.routes.boardings)));
    for k in 0..st.stop_id.len() {
        assert!(near(
            st.boardings[k],
            st.transfers_in[k] + st.first_boardings[k]
        ));
    }
    // at each stop, the load that leaves less the load that arrives is
    // those who board less those who alight
    let mut net: BTreeMap<&str, f64> = BTreeMap::new();
    let seg = &t.segments;
    for k in 0..seg.load.len() {
        assert!(seg.load[k] > 0.0);
        *net.entry(&seg.from_stop_id[k]).or_insert(0.0) += seg.load[k];
        *net.entry(&seg.to_stop_id[k]).or_insert(0.0) -= seg.load[k];
        if k > 0 {
            let before = (seg.pattern[k - 1], seg.stop_sequence[k - 1]);
            assert!(before < (seg.pattern[k], seg.stop_sequence[k]));
        }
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
    for k in 0..t.routes.route_id.len() {
        assert!(t.routes.boardings[k] > 0.0 && t.routes.max_load[k] > 0.0);
        assert!(t.routes.max_load[k] <= t.routes.boardings[k] * (1.0 + 1e-9));
    }
}

/// The assignment worked out in `parts` parts (from the core's own split)
/// and merged.
fn in_parts(
    net: &Network,
    o: &[(f64, f64)],
    d: &[(f64, f64)],
    demand: &[(u32, u32, f64)],
    p: &AssignParams,
    parts: usize,
) -> Result<DemandAssignment, RouteError> {
    let bytes: Vec<Vec<u8>> = (0..parts)
        .map(|k| crate::unstable::assign_demand_part(net, o, d, demand, p, k, parts))
        .collect::<Result<_, _>>()?;
    let refs: Vec<&[u8]> = bytes.iter().map(Vec::as_slice).collect();
    crate::unstable::assign_demand_merge(net, o, d, demand, p, &refs)
}

/// Worked out in parts, as the workers of the JavaScript package do, the
/// tables are those of the call in one piece to the last bit; parts out
/// of order or missing are refused.
fn check_parts(
    net: &Network,
    o: &[(f64, f64)],
    d: &[(f64, f64)],
    demand: &[(u32, u32, f64)],
    p: &AssignParams,
    whole: &DemandAssignment,
) {
    let whole = format!("{whole:?}");
    for parts in [1, 2, 3, 7, 64] {
        let t = in_parts(net, o, d, demand, p, parts).unwrap();
        assert_eq!(format!("{t:?}"), whole, "{parts} parts");
    }
    let bytes: Vec<Vec<u8>> = (0..3)
        .map(|k| crate::unstable::assign_demand_part(net, o, d, demand, p, k, 3).unwrap())
        .collect();
    let merge = |parts: &[&[u8]]| crate::unstable::assign_demand_merge(net, o, d, demand, p, parts);
    assert!(merge(&[&bytes[1], &bytes[0], &bytes[2]]).is_err());
    assert!(merge(&[&bytes[1], &bytes[2]]).is_err());
    assert!(merge(&[&bytes[0], &bytes[1][..bytes[1].len() - 1], &bytes[2]]).is_err());
    let mut other = p.clone();
    other.by_trip = !p.by_trip && p.method == AssignMethod::Shortest;
    if other.by_trip {
        assert!(crate::unstable::assign_demand_merge(
            net,
            o,
            d,
            demand,
            &other,
            &[&bytes[0], &bytes[1], &bytes[2]]
        )
        .is_err());
    }
}

/// The table of trips against the other tables and the tables of
/// `transit_patterns()`: summed over the trips it is `segments`; every
/// row is a trip of its pattern, with its route, direction, stops and
/// departure, and a period of it for a frequency-based trip; the rows
/// are in order and once each.
fn check_trips(net: &Network, t: &DemandAssignment) {
    let tr = t.trips.as_ref().expect("a table of trips");
    let n = tr.load.len();
    for v in [
        tr.pattern.len(),
        tr.route_id.len(),
        tr.direction_id.len(),
        tr.trip_id.len(),
        tr.frequency_start.len(),
        tr.stop_sequence.len(),
        tr.from_stop_id.len(),
        tr.to_stop_id.len(),
        tr.departure.len(),
    ] {
        assert_eq!(v, n);
    }
    let pat = transit_patterns(net, true).unwrap();
    let st = pat.stop_times.as_ref().unwrap();
    let first = first_rows(&pat);
    // (pattern, trip_id) -> (row of trips, first row of stop_times)
    let mut trips: BTreeMap<(u32, &str), (usize, usize)> = BTreeMap::new();
    let mut at = 0;
    for k in 0..pat.trips.trip_id.len() {
        let key = (pat.trips.pattern[k], pat.trips.trip_id[k].as_str());
        assert!(trips.insert(key, (k, at)).is_none(), "{key:?} named once");
        at += pat.patterns.n_stops[key.0 as usize] as usize;
    }
    let mut sums: BTreeMap<(u32, u32), f64> = BTreeMap::new();
    let mut last: Option<(u32, usize, i32, u32)> = None;
    for k in 0..n {
        let (p, seq) = (tr.pattern[k], tr.stop_sequence[k]);
        assert!(tr.load[k] > 0.0);
        *sums.entry((p, seq)).or_insert(0.0) += tr.load[k];
        let (row, times) = trips[&(p, tr.trip_id[k].as_str())];
        assert_eq!(tr.route_id[k], pat.patterns.route_id[p as usize]);
        assert_eq!(tr.direction_id[k], pat.trips.direction_id[row]);
        let base = first[p as usize] + seq as usize - 1;
        assert_eq!(tr.from_stop_id[k], pat.pattern_stops.stop_id[base]);
        assert_eq!(tr.to_stop_id[k], pat.pattern_stops.stop_id[base + 1]);
        let sti = times + seq as usize - 1;
        assert_eq!(
            (
                st.pattern[sti],
                st.trip_id[sti].as_str(),
                st.stop_sequence[sti]
            ),
            (p, tr.trip_id[k].as_str(), seq)
        );
        assert_eq!(tr.departure[k], st.departure[sti], "row {k}");
        let f = &pat.frequencies;
        match tr.frequency_start[k] {
            None => assert!(!pat.trips.frequency[row]),
            Some(start) => {
                assert!(pat.trips.frequency[row]);
                assert!((0..f.start.len()).any(|i| f.pattern[i] == p
                    && f.trip_id[i] == tr.trip_id[k]
                    && f.start[i] == start));
            }
        }
        let key = (p, row, tr.frequency_start[k].unwrap_or(i32::MIN), seq);
        if let Some(before) = last {
            assert!(before < key, "rows in order: {before:?} {key:?}");
        }
        last = Some(key);
    }
    let seg = &t.segments;
    assert_eq!(sums.len(), seg.load.len());
    for (k, (&(p, seq), &load)) in sums.iter().enumerate() {
        assert_eq!((seg.pattern[k], seg.stop_sequence[k]), (p, seq));
        assert!(
            close(seg.load[k], load),
            "{p} {seq}: {} {load}",
            seg.load[k]
        );
    }
}

/// The tables without the columns of the capacity.
fn capacities_without(t: &DemandAssignment) -> DemandAssignment {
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

/// With the table of trips, the other four tables are those without it.
fn without_trips(t: &DemandAssignment) -> DemandAssignment {
    let mut t = t.clone();
    t.trips = None;
    t
}

/// Every minute of every pair is the trip the expanded matrix reports
/// for it: the same routes, the same times. For networks of scheduled
/// trips, where that matrix has no random draws.
fn check_against_expanded(
    net: &Network,
    o: &[(f64, f64)],
    d: &[(f64, f64)],
    demand: &[(u32, u32, f64)],
    p: &AssignParams,
) -> [usize; 3] {
    let trace = choices(net, o, d, demand, p);
    let mut tp = p.transit();
    tp.n_threads = 0;
    let m = expanded_travel_time_matrix(net, o, d, &tp).unwrap();
    let layer = net.layer();
    let minutes = crate::transit::expanded::reported_minutes;
    let mut counts = [0; 3];
    for (row, minute, c) in &trace {
        let (from, to, _) = demand[*row as usize];
        let departure = p.departure_time + 60 * *minute as i32;
        let reported = m
            .origin(from as usize)
            .iter()
            .find(|r| r.to == to && r.departure == departure)
            .and_then(|r| {
                assert_eq!(r.draw, 1);
                r.trip.as_ref()
            });
        let what = format!("{from} to {to} at {}", hms(departure));
        match c {
            MinuteChoice::Unassigned => {
                assert!(reported.is_none(), "{what}: {reported:?}");
                counts[2] += 1;
            }
            MinuteChoice::Direct => {
                let b = reported.unwrap_or_else(|| panic!("{what}: no trip"));
                assert_eq!((b.routes.as_str(), b.n_rides), ("[WALK]", 0), "{what}");
                counts[1] += 1;
            }
            MinuteChoice::Transit {
                access,
                wait,
                ride,
                transfer,
                egress,
                total,
                rides,
            } => {
                let b = reported.unwrap_or_else(|| panic!("{what}: no trip"));
                let routes: Vec<&str> = rides
                    .iter()
                    .map(|r| layer.patterns[r.pattern as usize].route_id.as_str())
                    .collect();
                assert_eq!(b.routes, routes.join("|"), "{what}");
                assert_eq!(b.n_rides as usize, rides.len(), "{what}");
                let got = [
                    b.access_time,
                    b.wait_time,
                    b.ride_time,
                    b.transfer_time,
                    b.egress_time,
                ];
                let mine = [*access, *wait, *ride, *transfer, *egress].map(minutes);
                assert_eq!(got, mine, "{what}");
                assert_eq!(access + wait + ride + transfer + egress, *total, "{what}");
                assert_eq!(rides.iter().map(|r| r.ride_time).sum::<i32>(), *ride);
                counts[0] += 1;
            }
        }
    }
    counts
}

#[test]
fn the_tables_of_the_hand_made_feed() {
    let net = hand();
    let (o, d) = hand_points();
    let p = hand_params();
    // near A to near C, near A to near D, near B to near D, near B to a
    // block away, near A to the corner, and a pair without trips
    let demand = [
        (0, 0, 40.0),
        (0, 1, 10.0),
        (1, 1, 7.5),
        (1, 2, 3.0),
        (0, 3, 5.0),
        (1, 0, 0.0),
    ];
    let t = assign_demand(&net, &o, &d, &demand, &p).unwrap();
    check_conservation(&t);

    // the walks, which the streets decide: from the first origin to A and
    // from the second to B, from C and from D to the destinations near them
    let trace = choices(&net, &o, &d, &demand, &p);
    let ends = |row: u32| {
        trace
            .iter()
            .find_map(|(r, _, c)| match c {
                MinuteChoice::Transit { access, egress, .. } if *r == row => {
                    Some((*access, *egress))
                }
                _ => None,
            })
            .unwrap()
    };
    let (w_a, w_c) = ends(0);
    let (_, w_d) = ends(1);
    let (w_b, _) = ends(2);
    assert!(
        (0..240).contains(&w_a) && (0..300).contains(&w_b),
        "{w_a} {w_b}"
    );

    // Near A to near C. A traveller who leaves at minute m is at A at
    // m + w_a and boards what leaves more than 60 s later: R1 at 08:10
    // (at C at 08:20) while 60 m + w_a + 60 < 600, afterwards RX at 08:24
    // (at C at 08:30).
    let on_r1 = (0..20).filter(|m| 60 * m + w_a + 60 < 600).count() as i32;
    assert!((5..=9).contains(&on_r1));
    let on_rx = 20 - on_r1;
    let share = 40.0 / 20.0;
    // Near A to near D: RX to C and R2 from C at 08:32, at D at 08:42, at
    // every minute. (While R1 can be caught, R1 to B or C and R2 from
    // there get to D at 08:42 too: of trips that arrive together the
    // search keeps the one found at the later departure minutes, as the
    // expanded matrix does.)
    // Near B to near D: R2 at 08:27. Near B to a block away: on foot.
    // Near A to the corner: nothing within a 10-minute walk.
    let pat = transit_patterns(&net, false).unwrap();
    let pattern_of = |route: &str| {
        pat.patterns
            .route_id
            .iter()
            .position(|r| r == route)
            .unwrap() as u32
    };
    let (r1, rx, r2) = (pattern_of("R1"), pattern_of("RX"), pattern_of("R2"));
    let first = first_rows(&pat);
    let metres = |p: u32, seq: usize| {
        let base = first[p as usize];
        pat.pattern_stops.shape_dist[base + seq].unwrap()
            - pat.pattern_stops.shape_dist[base + seq - 1].unwrap()
    };

    let seg = &t.segments;
    let mut rows: Vec<(u32, u32, &str, &str, f64)> = vec![
        (r1, 1, "hand:A", "hand:B", share * f64::from(on_r1)),
        (r1, 2, "hand:B", "hand:C", share * f64::from(on_r1)),
        (rx, 1, "hand:A", "hand:C", share * f64::from(on_rx) + 10.0),
        (r2, 1, "hand:B", "hand:C", 7.5),
        (r2, 2, "hand:C", "hand:D", 17.5),
    ];
    rows.sort_by_key(|r| (r.0, r.1));
    assert_eq!(seg.load.len(), 5);
    for (k, &(p, seq, from, to, load)) in rows.iter().enumerate() {
        assert_eq!((seg.pattern[k], seg.stop_sequence[k]), (p, seq));
        assert_eq!(
            (seg.from_stop_id[k].as_str(), seg.to_stop_id[k].as_str()),
            (from, to)
        );
        assert!(
            close(seg.load[k], load),
            "{from} {to}: {} {load}",
            seg.load[k]
        );
        let (route, dir) = match p {
            p if p == r1 => ("R1", Some(0)),
            p if p == rx => ("RX", None),
            _ => ("R2", Some(1)),
        };
        assert_eq!(
            (seg.route_id[k].as_str(), seg.direction_id[k]),
            (route, dir)
        );
    }

    let st = &t.stops;
    assert_eq!(st.stop_id, ["hand:A", "hand:B", "hand:C", "hand:D"]);
    let expect = [
        // boardings, alightings, transfers in, first boardings
        [50.0, 0.0, 0.0, 50.0],
        [7.5, 0.0, 0.0, 7.5],
        [10.0, 50.0, 10.0, 0.0],
        [0.0, 17.5, 0.0, 0.0],
    ];
    for (k, e) in expect.iter().enumerate() {
        let got = [
            st.boardings[k],
            st.alightings[k],
            st.transfers_in[k],
            st.first_boardings[k],
        ];
        assert!(
            (0..4).all(|i| close(got[i], e[i])),
            "{}: {got:?}",
            st.stop_id[k]
        );
    }

    // the routes in the order of the network's
    let rt = &t.routes;
    assert_eq!(rt.route_id, ["R1", "R2", "RX"]);
    assert_eq!(rt.direction_id, [Some(0), Some(1), None]);
    let on = |n: i32| share * f64::from(n);
    let boardings = [on(on_r1), 17.5, on(on_rx) + 10.0];
    let hours = [
        on(on_r1) * 10.0 / 60.0,
        (7.5 * 15.0 + 10.0 * 10.0) / 60.0,
        (on(on_rx) + 10.0) * 6.0 / 60.0,
    ];
    let km = [
        on(on_r1) * (metres(r1, 1) + metres(r1, 2)) / 1000.0,
        (7.5 * metres(r2, 1) + 17.5 * metres(r2, 2)) / 1000.0,
        (on(on_rx) + 10.0) * metres(rx, 1) / 1000.0,
    ];
    let max = [
        (on(on_r1), "hand:A", "hand:B"),
        (17.5, "hand:C", "hand:D"),
        (on(on_rx) + 10.0, "hand:A", "hand:C"),
    ];
    for k in 0..3 {
        assert!(close(rt.boardings[k], boardings[k]), "{k}");
        assert!(close(rt.passenger_hours[k], hours[k]), "{k}");
        assert!(close(rt.passenger_km[k].unwrap(), km[k]), "{k}");
        assert!(close(rt.max_load[k], max[k].0), "{k}");
        assert_eq!(
            (
                rt.max_load_from_stop_id[k].as_str(),
                rt.max_load_to_stop_id[k].as_str()
            ),
            (max[k].1, max[k].2)
        );
    }

    let pr = &t.pairs;
    assert_eq!(pr.origin, [0, 0, 1, 1, 0, 1]);
    assert_eq!(pr.destination, [0, 1, 1, 2, 3, 0]);
    assert_eq!(pr.trips, [40.0, 10.0, 7.5, 3.0, 5.0, 0.0]);
    assert_eq!(pr.assigned, [40.0, 10.0, 7.5, 0.0, 0.0, 0.0]);
    assert_eq!(pr.direct, [0.0, 0.0, 0.0, 3.0, 0.0, 0.0]);
    assert_eq!(pr.unassigned, [0.0, 0.0, 0.0, 0.0, 5.0, 0.0]);
    assert_eq!(pr.rides[..3], [Some(1.0), Some(2.0), Some(1.0)]);
    assert!(pr.travel_time[3..].iter().all(Option::is_none));
    assert!(pr.rides[3..].iter().all(Option::is_none));
    // the means over the 20 departure minutes, in seconds: m runs 0..20
    let minutes: i32 = (0..20).sum::<i32>() * 60;
    let late: i32 = (on_r1..20).sum::<i32>() * 60;
    let early = minutes - late;
    let mean = |seconds: i32| Some(f64::from(seconds) / 20.0 / 60.0);
    // near A to near C: at C at 08:20 or 08:30
    let total_0 = on_r1 * 20 * M - early + on_rx * 30 * M - late + 20 * w_c;
    let ride_0 = on_r1 * 10 * M + on_rx * 6 * M;
    let wait_0 = on_r1 * 10 * M - early + on_rx * 24 * M - late - 20 * w_a;
    // near A to near D: at D at 08:42, on RX from 08:24 and R2 from 08:32
    let total_1 = 20 * 42 * M - minutes + 20 * w_d;
    let wait_1 = 20 * 24 * M - minutes - 20 * w_a + 20 * 2 * M;
    // near B to near D: on R2 from 08:27
    let total_2 = 20 * 42 * M - minutes + 20 * w_d;
    let wait_2 = 20 * 27 * M - minutes - 20 * w_b;
    let expect = [
        (total_0, wait_0, 20 * (w_a + w_c), ride_0),
        (total_1, wait_1, 20 * (w_a + w_d), 20 * 16 * M),
        (total_2, wait_2, 20 * (w_b + w_d), 20 * 15 * M),
    ];
    for (k, &(total, wait, walk, ride)) in expect.iter().enumerate() {
        assert!(close_opt(pr.travel_time[k], mean(total)), "{k}");
        assert!(close_opt(pr.wait_time[k], mean(wait)), "{k}");
        assert!(close_opt(pr.walk_time[k], mean(walk)), "{k}");
        assert!(close_opt(pr.ride_time[k], mean(ride)), "{k}");
    }

    // the same tables added up minute by minute, and every minute as the
    // expanded matrix has it
    brute_of_choices(&net, &demand, p.time_window, &trace).check(&t, &demand, true);
    let counts = check_against_expanded(&net, &o, &d, &demand, &p);
    assert_eq!(counts, [60, 20, 20]);
}

/// `RF` runs A-C in 6 minutes every 10 minutes all morning, without fixed
/// times: every traveller waits the 60 s it takes to board and half a
/// headway, whatever the departure minute.
#[test]
fn a_frequency_route_is_boarded_after_its_expected_wait() {
    let net = grid_network(
        "route_id,agency_id,route_short_name,route_long_name,route_type\nRF,AG,F,Freq,3\n",
        "route_id,service_id,trip_id,direction_id\nRF,WK,f1,0\n",
        "trip_id,arrival_time,departure_time,stop_id,stop_sequence\n\
f1,00:00:00,00:00:00,A,1\nf1,00:06:00,00:06:00,C,2\n",
        Some("trip_id,start_time,end_time,headway_secs\nf1,06:00:00,12:00:00,600\n"),
    );
    assert!(net.layer().has_frequencies);
    let (o, d) = hand_points();
    let p = hand_params();
    let demand = [(0, 0, 12.0)];
    let t = assign_demand(&net, &o, &d, &demand, &p).unwrap();
    check_conservation(&t);
    assert_eq!(t.segments.load, [12.0]);
    assert_eq!(t.pairs.assigned, [12.0]);
    assert_eq!(t.pairs.wait_time, [Some(6.0)]);
    assert_eq!(t.pairs.ride_time, [Some(6.0)]);
    let (total, walk) = (
        t.pairs.travel_time[0].unwrap(),
        t.pairs.walk_time[0].unwrap(),
    );
    assert!(close(total, 12.0 + walk));
    assert!(close(t.routes.passenger_hours[0], 1.2));
    // twice as often: 150 s less of wait
    let net = grid_network(
        "route_id,agency_id,route_short_name,route_long_name,route_type\nRF,AG,F,Freq,3\n",
        "route_id,service_id,trip_id,direction_id\nRF,WK,f1,0\n",
        "trip_id,arrival_time,departure_time,stop_id,stop_sequence\n\
f1,00:00:00,00:00:00,A,1\nf1,00:06:00,00:06:00,C,2\n",
        Some("trip_id,start_time,end_time,headway_secs\nf1,06:00:00,12:00:00,300\n"),
    );
    let t = assign_demand(&net, &o, &d, &demand, &p).unwrap();
    assert_eq!(t.pairs.wait_time, [Some(3.5)]);
    brute_of_choices(&net, &demand, 20, &choices(&net, &o, &d, &demand, &p))
        .check(&t, &demand, true);
}

#[test]
fn demand_that_cannot_be_read_is_refused() {
    let net = hand();
    let (o, d) = hand_points();
    let p = hand_params();
    let err = |demand: &[(u32, u32, f64)]| match assign_demand(&net, &o, &d, demand, &p) {
        Err(RouteError::Invalid(m)) => m,
        other => panic!("{other:?}"),
    };
    assert!(err(&[(2, 0, 1.0)]).contains("origin 2"));
    assert!(err(&[(0, 4, 1.0)]).contains("destination 4"));
    assert!(err(&[(0, 0, -1.0)]).contains("not negative"));
    assert!(err(&[(0, 0, f64::NAN)]).contains("not negative"));
    assert!(err(&[(0, 0, f64::INFINITY)]).contains("not negative"));
    assert!(err(&[(0, 0, 1.0), (0, 1, 1.0), (0, 0, 2.0)]).contains("row 3"));
    let mut bad = hand_params();
    bad.time_window = 0;
    assert!(assign_demand(&net, &o, &d, &[(0, 0, 1.0)], &bad).is_err());
    let mut bad = hand_params();
    bad.date = 0;
    assert!(assign_demand(&net, &o, &d, &[(0, 0, 1.0)], &bad).is_err());
    // no demand at all: empty tables
    let t = assign_demand(&net, &o, &d, &[], &p).unwrap();
    assert_eq!(t, DemandAssignment::default());
    let t = assign_demand(&net, &o, &d, &[(0, 0, 0.0)], &p).unwrap();
    assert!(t.segments.load.is_empty() && t.stops.stop_id.is_empty());
    assert_eq!(t.pairs.unassigned, [0.0]);
    // a cancelled call
    let cancelled = hand_params();
    cancelled.cancel.cancel();
    assert_eq!(
        assign_demand(&net, &o, &d, &[(0, 0, 1.0)], &cancelled),
        Err(RouteError::Cancelled)
    );
}

/// The points of a sample's CSV, `(lat, lon)`.
fn spo_points(dir: &str) -> Vec<(f64, f64)> {
    let text = std::fs::read_to_string(format!("{dir}/spo_points.csv")).unwrap();
    text.lines()
        .skip(1)
        .map(|l| {
            let f: Vec<&str> = l.split(',').collect();
            (f[2].parse().unwrap(), f[1].parse().unwrap())
        })
        .collect()
}

/// Demand between `n` points: each ordered pair with a chance of `p`, a
/// number of trips that is not whole.
fn random_demand(n: u32, p: f64, seed: u64) -> Vec<(u32, u32, f64)> {
    let mut rng = Rng(seed);
    let mut v = Vec::new();
    for o in 0..n {
        for d in 0..n {
            if o != d && rng.unit() < p {
                v.push((o, d, 0.25 + (rng.unit() * 400.0).floor() / 8.0));
            }
        }
    }
    v
}

fn sample_params(window: i32) -> AssignParams {
    let mut p = AssignParams::default();
    p.date = DATE;
    p.departure_time = 14 * H;
    p.time_window = window;
    p.max_trip_duration = 90;
    p.max_walk_time = 30;
    p
}

fn scaled(demand: &[(u32, u32, f64)], by: f64) -> Vec<(u32, u32, f64)> {
    demand.iter().map(|&(o, d, t)| (o, d, t * by)).collect()
}

/// The properties of any assignment, on a network and its points.
fn check_properties(net: &Network, pts: &[(f64, f64)], demand: &[(u32, u32, f64)], window: i32) {
    let mut p = sample_params(window);
    p.n_threads = 1;
    let one = assign_demand(net, pts, pts, demand, &p).unwrap();
    check_conservation(&one);
    assert!(one.segments.load.len() > 10, "the sample loads something");
    let trace = choices(net, pts, pts, demand, &p);
    assert_eq!(trace.len(), demand.len() * window as usize);
    brute_of_choices(net, demand, window, &trace).check(&one, demand, true);

    // the number of threads changes nothing
    for threads in [2, 8] {
        p.n_threads = threads;
        let t = assign_demand(net, pts, pts, demand, &p).unwrap();
        assert_eq!(format!("{t:?}"), format!("{one:?}"), "{threads} threads");
    }
    p.n_threads = 0;
    check_parts(net, pts, pts, demand, &p, &one);

    // the table of trips changes no other table, adds up to the segments,
    // and does not depend on the threads or the parts either
    p.by_trip = true;
    p.n_threads = 1;
    let trips = assign_demand(net, pts, pts, demand, &p).unwrap();
    assert_eq!(format!("{:?}", without_trips(&trips)), format!("{one:?}"));
    check_trips(net, &trips);
    for threads in [2, 8] {
        p.n_threads = threads;
        let t = assign_demand(net, pts, pts, demand, &p).unwrap();
        assert_eq!(format!("{t:?}"), format!("{trips:?}"), "{threads} threads");
    }
    p.n_threads = 0;
    check_parts(net, pts, pts, demand, &p, &trips);
    p.by_trip = false;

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

    // the demand of each pair split between two calls adds up to the same
    let a = assign_demand(net, pts, pts, &scaled(demand, 0.375), &p).unwrap();
    let b = assign_demand(net, pts, pts, &scaled(demand, 0.625), &p).unwrap();
    let adds = |x: &[f64], y: &[f64], z: &[f64]| {
        x.len() == z.len() && (0..z.len()).all(|k| close(x[k] + y[k], z[k]))
    };
    assert!(adds(&a.segments.load, &b.segments.load, &one.segments.load));
    assert!(adds(
        &a.stops.boardings,
        &b.stops.boardings,
        &one.stops.boardings
    ));
    assert!(adds(
        &a.stops.alightings,
        &b.stops.alightings,
        &one.stops.alightings
    ));
    assert!(adds(
        &a.routes.boardings,
        &b.routes.boardings,
        &one.routes.boardings
    ));
    assert!(adds(
        &a.pairs.assigned,
        &b.pairs.assigned,
        &one.pairs.assigned
    ));
    assert!(adds(&a.pairs.direct, &b.pairs.direct, &one.pairs.direct));
    assert_eq!(a.pairs.travel_time, one.pairs.travel_time);
    assert_eq!(
        a.routes.max_load_from_stop_id,
        one.routes.max_load_from_stop_id
    );

    // only the pairs that walk: nothing is loaded
    let walkers: Vec<(u32, u32, f64)> = (0..demand.len())
        .filter(|&k| one.pairs.assigned[k] == 0.0 && one.pairs.direct[k] > 0.0)
        .map(|k| demand[k])
        .collect();
    assert!(!walkers.is_empty(), "the sample has pairs that walk");
    let w = assign_demand(net, pts, pts, &walkers, &p).unwrap();
    assert!(w.segments.load.is_empty() && w.stops.stop_id.is_empty());
    assert!(w.routes.route_id.is_empty());
    assert!(w.pairs.assigned.iter().all(|&x| x == 0.0));
    assert!(w.pairs.direct.iter().all(|&x| x > 0.0));
}

#[test]
fn the_sums_hold_on_the_sample_with_frequencies() {
    let Some(dir) = crate::sample_data::spo() else {
        return;
    };
    let net = crate::build_from_dir(dir, &Default::default()).unwrap();
    assert!(net.layer().has_frequencies);
    let pts = spo_points(dir);
    let pts = &pts[..pts.len().min(60)];
    let demand = random_demand(pts.len() as u32, 0.3, 5);
    check_properties(&net, pts, &demand, 12);
}

/// The trips of one departure minute against those of
/// `detailed_itineraries()` for the same pairs and minute. The counts of
/// pairs: `[the same rides and time, the same rides with another time on
/// the last street leg alone, the same time by other rides, other rides
/// and another time, a trip by public transport in one of the two only,
/// no public transport in either and the same outcome, the trip on the
/// streets in one of the two only]`.
///
/// For the pairs of the first two and of the sixth kind, the tables are
/// added up from the itineraries (each ride's stops read from
/// `pattern_stops`) and compared with the assignment of those pairs, value
/// by value but for the times that hold a street leg.
///
/// The two functions search the same timetable but time the streets
/// apart: the assignment, as the matrices, reaches a destination from a
/// stop by the walking tables of the stops, the itinerary planner by a
/// street search from the destination; they differ by seconds, which
/// decides between trips that are seconds apart.
fn compare_with_itineraries(
    net: &Network,
    pts: &[(f64, f64)],
    demand: &[(u32, u32, f64)],
    p: &AssignParams,
) -> [usize; 7] {
    assert_eq!(p.time_window, 1);
    let trace = choices(net, pts, pts, demand, p);
    let pat = transit_patterns(net, false).unwrap();
    let first = first_rows(&pat);
    let mut ip = ItineraryParams::default();
    ip.transit_modes = p.transit_modes.clone();
    ip.date = p.date;
    ip.departure_time = p.departure_time;
    ip.time_window = 1;
    ip.max_walk_time = p.max_walk_time;
    ip.max_trip_duration = p.max_trip_duration;
    ip.max_rides = p.max_rides;
    ip.shortest_path = true;
    let o: Vec<(f64, f64)> = demand.iter().map(|x| pts[x.0 as usize]).collect();
    let d: Vec<(f64, f64)> = demand.iter().map(|x| pts[x.1 as usize]).collect();
    let its = detailed_itineraries(net, &o, &d, &ip).unwrap();
    let debug = std::env::var("PEABIRU_ASSIGN_DEBUG").is_ok();
    let mut counts = [0; 7];
    let mut brute = Brute::default();
    let mut same: Vec<(u32, u32, f64)> = Vec::new();
    for (row, _, c) in &trace {
        let it = its[*row as usize].first();
        let rides: Vec<BruteRide> = it
            .map(|it| {
                it.legs
                    .iter()
                    .filter_map(|l| {
                        Some((
                            l.pattern?,
                            l.board_stop_sequence?,
                            l.alight_stop_sequence?,
                            l.duration_s,
                        ))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let kind = match c {
            MinuteChoice::Transit {
                total,
                egress,
                rides: mine,
                ..
            } if !rides.is_empty() => {
                let mine: Vec<BruteRide> = mine
                    .iter()
                    .map(|r| (r.pattern, r.board_pos + 1, r.alight_pos + 1, r.ride_time))
                    .collect();
                let it = it.expect("an itinerary");
                let last = it.legs.iter().rposition(|l| l.pattern.is_some()).unwrap();
                let its_egress: i32 = it.legs[last + 1..].iter().map(|l| l.duration_s).sum();
                let same_time = *total == it.total_duration_s;
                match (mine == rides, same_time) {
                    (true, true) => 0,
                    (true, false) if total - egress == it.total_duration_s - its_egress => 1,
                    (false, true) => 2,
                    _ => 3,
                }
            }
            MinuteChoice::Transit { .. } => 4,
            _ if !rides.is_empty() => 4,
            MinuteChoice::Direct if it.is_some() => 5,
            MinuteChoice::Unassigned if it.is_none() => 5,
            _ => 6,
        };
        counts[kind] += 1;
        if debug && [2, 3, 4, 6].contains(&kind) {
            let legs: Vec<_> = it
                .map(|it| {
                    it.legs
                        .iter()
                        .map(|l| (l.route.as_str(), l.duration_s, l.wait_s, l.pattern))
                        .collect()
                })
                .unwrap_or_default();
            let total = it.map(|it| it.total_duration_s);
            eprintln!("row {row} kind {kind}: {c:?}\n   itinerary {total:?} {legs:?}");
        }
        if ![0, 1, 5].contains(&kind) {
            continue;
        }
        // the tables the itineraries give
        let (from, to, share) = demand[*row as usize];
        let k = same.len() as u32;
        same.push((from, to, share));
        match it {
            None => brute.add(&pat, &first, k, share, 2, &[], (0, 0, 0)),
            Some(_) if rides.is_empty() => brute.add(&pat, &first, k, share, 1, &[], (0, 0, 0)),
            Some(it) => {
                let wait: i32 = it.legs.iter().map(|l| l.wait_s).sum();
                let street: i32 = it
                    .legs
                    .iter()
                    .filter(|l| l.pattern.is_none())
                    .map(|l| l.duration_s)
                    .sum();
                let times = (it.total_duration_s, wait, street);
                brute.add(&pat, &first, k, share, 0, &rides, times);
            }
        }
    }
    let t = assign_demand(net, pts, pts, &same, p).unwrap();
    brute.check(&t, &same, false);
    counts
}

#[test]
fn a_minute_on_the_sample_with_frequencies_against_the_itineraries() {
    let Some(dir) = crate::sample_data::spo() else {
        return;
    };
    let net = crate::build_from_dir(dir, &Default::default()).unwrap();
    let pts = spo_points(dir);
    let pts = &pts[..pts.len().min(40)];
    let demand = random_demand(pts.len() as u32, 0.25, 9);
    let mut all = [0; 7];
    for minute in [0, 7, 31] {
        let mut p = sample_params(1);
        p.departure_time += minute * 60;
        let c = compare_with_itineraries(&net, pts, &demand, &p);
        for k in 0..7 {
            all[k] += c[k];
        }
    }
    eprintln!("spo, assignment x itineraries: {all:?}");
    // measured: [0, 203, 0, 0, 15, 916, 0]
    assert!(all[0] + all[1] > 150 && all[2] + all[3] == 0);
    assert!(all[4] + all[6] <= 30);
}

/// Points spread over the middle of the Porto Alegre sample.
fn poa_points(n: usize) -> Vec<(f64, f64)> {
    let mut rng = Rng(2019);
    (0..n)
        .map(|_| (-30.11 + 0.11 * rng.unit(), -51.24 + 0.11 * rng.unit()))
        .collect()
}

#[test]
fn the_sums_hold_on_the_sample_with_timetables() {
    let Some(dir) = crate::sample_data::poa() else {
        return;
    };
    let net = crate::build_from_dir(&dir, &Default::default()).unwrap();
    assert!(!net.layer().has_frequencies);
    let pts = poa_points(40);
    let demand = random_demand(pts.len() as u32, 0.3, 5);
    check_properties(&net, &pts, &demand, 15);
    // every minute is the trip of the expanded matrix
    let mut p = sample_params(15);
    p.n_threads = 0;
    let counts = check_against_expanded(&net, &pts, &pts, &demand, &p);
    eprintln!("poa, [transit, direct, unassigned] minutes as the expanded matrix: {counts:?}");
    assert!(counts[0] > 1000);
}

#[test]
fn a_minute_on_the_sample_with_timetables_against_the_itineraries() {
    let Some(dir) = crate::sample_data::poa() else {
        return;
    };
    let net = crate::build_from_dir(&dir, &Default::default()).unwrap();
    let pts = poa_points(40);
    let demand = random_demand(pts.len() as u32, 0.3, 5);
    let mut all = [0; 7];
    for minute in [0, 13, 47] {
        let mut p = sample_params(1);
        p.departure_time += minute * 60;
        let c = compare_with_itineraries(&net, &pts, &demand, &p);
        for k in 0..7 {
            all[k] += c[k];
        }
    }
    eprintln!("poa, assignment x itineraries: {all:?}");
    assert!(all[0] + all[1] > 800);
    assert!(all[2] + all[3] + all[4] + all[6] <= 20);
}

mod capacities;
mod frequency_share;
mod limits;
mod trips;
