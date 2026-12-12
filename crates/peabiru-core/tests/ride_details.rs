//! The tables of `transit_patterns()` and the ride of each leg of an
//! itinerary (stops, trip, pattern), which join to them: on the São Paulo
//! sample of the repository (frequency-based, so through `trip_options()`)
//! and, with `PEABIRU_POA=<dir>`, on the Porto Alegre sample (scheduled
//! trips, through `detailed_itineraries()` with both of its routers).

#[path = "../src/sample_data.rs"]
mod sample_data;

use peabiru_core::{
    build_from_dir, detailed_itineraries, transit_patterns, transit_routes, transit_stops,
    trip_options, write_itineraries_csv, write_itineraries_csv_with, BuildOptions, Itinerary,
    ItineraryColumns, ItineraryLeg, ItineraryParams, Network, TransitMode, TransitPatterns,
    TripOptionsParams,
};
use std::collections::HashMap;

/// An origin and a destination, `(lat, lon)` each.
type Pair = ((f64, f64), (f64, f64));

/// The tables indexed for the joins a user would make.
struct Joined {
    t: TransitPatterns,
    /// First row of each pattern in `pattern_stops`.
    first_stop: Vec<usize>,
    /// `(pattern, trip_id)` -> first row in `stop_times`.
    trip_times: HashMap<(u32, String), usize>,
    /// `(pattern, trip_id)` -> row in `trips`.
    trip_row: HashMap<(u32, String), usize>,
}

fn joined(net: &Network) -> Joined {
    let t = transit_patterns(net, true).unwrap();
    let mut first_stop = Vec::new();
    for (row, &seq) in t.pattern_stops.stop_sequence.iter().enumerate() {
        if seq == 1 {
            first_stop.push(row);
        }
    }
    assert_eq!(first_stop.len(), t.patterns.pattern.len());
    let st = t.stop_times.as_ref().unwrap();
    let mut trip_times = HashMap::new();
    for (row, &seq) in st.stop_sequence.iter().enumerate() {
        if seq == 1 {
            let key = (st.pattern[row], st.trip_id[row].clone());
            assert!(trip_times.insert(key, row).is_none(), "a trip named twice");
        }
    }
    let trip_row = (0..t.trips.trip_id.len())
        .map(|row| ((t.trips.pattern[row], t.trips.trip_id[row].clone()), row))
        .collect();
    Joined {
        t,
        first_stop,
        trip_times,
        trip_row,
    }
}

/// What the tables must say whatever the network.
fn check_tables(net: &Network, j: &Joined) {
    let t = &j.t;
    let layer = net.transit().unwrap();
    let n = t.patterns.pattern.len();
    assert_eq!(n, layer.n_patterns());
    assert!(t.patterns.pattern.iter().copied().eq(0..n as u32));
    let stops = transit_stops(net);
    let known: std::collections::HashSet<&str> = stops.stop_id.iter().map(String::as_str).collect();
    let routes = transit_routes(net).unwrap();
    let ps = &t.pattern_stops;
    let st = t.stop_times.as_ref().unwrap();
    assert_eq!(
        ps.pattern.len(),
        t.patterns.n_stops.iter().sum::<u32>() as usize
    );
    assert_eq!(
        t.trips.trip_id.len(),
        t.patterns.n_trips.iter().sum::<u32>() as usize
    );
    let (mut stop_row, mut trip_row, mut time_row) = (0, 0, 0);
    for p in 0..n {
        assert_eq!(t.patterns.route_id[p], routes.route_id[p]);
        assert_eq!(t.patterns.mode[p], routes.mode[p]);
        let n_stops = t.patterns.n_stops[p] as usize;
        assert!(n_stops >= 1);
        assert_eq!(j.first_stop[p], stop_row);
        let dist = &ps.shape_dist[stop_row..stop_row + n_stops];
        // all of a pattern's distances or none
        assert!(dist.iter().all(Option::is_some) || dist.iter().all(Option::is_none));
        if let Some(first) = dist[0] {
            assert_eq!(first, 0.0);
            assert!(dist.windows(2).all(|w| w[0].unwrap() <= w[1].unwrap()));
        }
        for k in 0..n_stops {
            assert_eq!(ps.pattern[stop_row + k], p as u32);
            assert_eq!(ps.stop_sequence[stop_row + k], k as u32 + 1);
            assert!(known.contains(ps.stop_id[stop_row + k].as_str()));
        }
        stop_row += n_stops;
        let mut directions = Vec::new();
        let mut previous = i32::MIN;
        for _ in 0..t.patterns.n_trips[p] {
            assert_eq!(t.trips.pattern[trip_row], p as u32);
            assert!(t.trips.direction_id[trip_row].map_or(true, |d| d <= 1));
            directions.push(t.trips.direction_id[trip_row]);
            assert!(previous <= t.trips.first_departure[trip_row]);
            previous = t.trips.first_departure[trip_row];
            for k in 0..n_stops {
                assert_eq!(st.trip_id[time_row + k], t.trips.trip_id[trip_row]);
                assert_eq!(st.pattern[time_row + k], p as u32);
                assert_eq!(st.stop_sequence[time_row + k], k as u32 + 1);
                assert!(st.arrival[time_row + k] <= st.departure[time_row + k]);
            }
            assert_eq!(t.trips.first_departure[trip_row], st.departure[time_row]);
            assert_eq!(
                t.trips.last_arrival[trip_row],
                st.arrival[time_row + n_stops - 1]
            );
            time_row += n_stops;
            trip_row += 1;
        }
        let same = directions.windows(2).all(|w| w[0] == w[1]);
        let expected = if same {
            directions.first().copied().flatten()
        } else {
            None
        };
        assert_eq!(t.patterns.direction_id[p], expected);
    }
    assert_eq!(time_row, st.trip_id.len());
    // without the stop times the other tables are the same
    let mut plain = transit_patterns(net, false).unwrap();
    assert!(plain.stop_times.is_none());
    plain.stop_times = t.stop_times.clone();
    assert_eq!(&plain, t);
}

/// Seconds from the itinerary's departure to the boarding of leg `k`.
fn board_offset(it: &Itinerary, k: usize) -> i32 {
    it.legs[..k]
        .iter()
        .map(|l| l.duration_s + l.wait_s)
        .sum::<i32>()
        + it.legs[k].wait_s
}

/// A ride joined to the tables: its stops, its trip's times. Returns
/// whether the trip is named.
fn check_ride(j: &Joined, it: &Itinerary, k: usize) -> bool {
    let l = &it.legs[k];
    let t = &j.t;
    let p = l.pattern.expect("a ride names its pattern");
    let (b, a) = (
        l.board_stop_sequence.unwrap() as usize,
        l.alight_stop_sequence.unwrap() as usize,
    );
    assert!(1 <= b && b < a && a <= t.patterns.n_stops[p as usize] as usize);
    assert_eq!(l.route, t.patterns.route_id[p as usize]);
    assert_eq!(l.mode, t.patterns.mode[p as usize]);
    // the join with pattern_stops: the stops of the ride, the first and
    // last being where it boards and alights
    let first = j.first_stop[p as usize];
    let ps = &t.pattern_stops;
    let stops = &ps.stop_id[first + b - 1..first + a];
    assert_eq!(stops.len(), a - b + 1);
    assert_eq!(stops[0], l.board_stop_id);
    assert_eq!(stops[stops.len() - 1], l.alight_stop_id);
    assert!(ps.pickup[first + b - 1] && ps.dropoff[first + a - 1]);
    if let (Some(from), Some(to)) = (ps.shape_dist[first + b - 1], ps.shape_dist[first + a - 1]) {
        assert!(
            (to - from - f64::from(l.distance)).abs() <= 0.5 + 1e-6,
            "distance {} of a ride from {from} to {to}",
            l.distance
        );
    }
    if l.trip_id.is_empty() {
        assert_eq!(l.direction_id, None);
        return false;
    }
    let key = (p, l.trip_id.clone());
    let row = j.trip_row[&key];
    assert_eq!(l.direction_id, t.trips.direction_id[row]);
    // the join with stop_times: when the ride boards and how long it takes
    let st = t.stop_times.as_ref().unwrap();
    let times = j.trip_times[&key];
    let (departs, arrives) = (st.departure[times + b - 1], st.arrival[times + a - 1]);
    assert_eq!(arrives - departs, l.duration_s);
    if !t.trips.frequency[row] {
        assert_eq!(departs, it.departure_s + board_offset(it, k));
    }
    true
}

fn check_street_leg(l: &ItineraryLeg) {
    assert!(l.board_stop_id.is_empty() && l.alight_stop_id.is_empty() && l.trip_id.is_empty());
    assert_eq!(
        (
            l.pattern,
            l.direction_id,
            l.board_stop_sequence,
            l.alight_stop_sequence
        ),
        (None, None, None, None)
    );
}

/// Every leg of the itineraries; `(rides, rides whose trip is named)`.
fn check_itineraries(j: &Joined, its: &[Vec<Itinerary>]) -> (usize, usize) {
    let (mut rides, mut named) = (0, 0);
    for it in its.iter().flatten() {
        for (k, l) in it.legs.iter().enumerate() {
            if l.route.is_empty() {
                check_street_leg(l);
            } else {
                rides += 1;
                named += usize::from(check_ride(j, it, k));
            }
        }
    }
    (rides, named)
}

fn spo_points(spo: &str) -> Vec<(f64, f64)> {
    let text = std::fs::read_to_string(format!("{spo}/spo_points.csv")).unwrap();
    text.lines()
        .skip(1)
        .map(|line| {
            let f: Vec<&str> = line.split(',').collect();
            (f[2].parse().unwrap(), f[1].parse().unwrap())
        })
        .collect()
}

#[test]
fn tables_and_rides_of_the_frequency_sample() {
    let Some(spo) = sample_data::spo() else {
        return;
    };
    let net = build_from_dir(spo, &BuildOptions::default()).unwrap();
    let j = joined(&net);
    check_tables(&net, &j);
    let t = &j.t;
    // the sample: frequency-based trips with a direction, no shapes.txt
    assert!(t.trips.frequency.iter().all(|&f| f));
    assert!(t.trips.direction_id.iter().all(Option::is_some));
    assert!(t.patterns.shape_id.iter().all(Option::is_none));
    assert!(t.patterns.direction_id.iter().any(Option::is_some));
    // the crop leaves stops of some patterns off the streets: no
    // distances for those, distances for the others
    let dist = &t.pattern_stops.shape_dist;
    assert!(dist.iter().any(Option::is_some) && dist.iter().any(Option::is_none));
    // a template's times count from the vehicle's start
    let st = t.stop_times.as_ref().unwrap();
    for (row, &seq) in st.stop_sequence.iter().enumerate() {
        if seq == 1 {
            assert_eq!(st.arrival[row], 0);
        }
    }

    let pts = spo_points(spo);
    let (origins, destinations): (Vec<_>, Vec<_>) = (0..pts.len())
        .flat_map(|o| [(o, (o + 7) % pts.len()), (o, (o + 13) % pts.len())])
        .map(|(o, d)| (pts[o], pts[d]))
        .unzip();
    let mut p = TripOptionsParams::default();
    p.transit_modes = TransitMode::ALL.to_vec();
    p.date = 20190513;
    p.departure_time = 14 * 3600;
    p.time_window = 5;
    let options = trip_options(&net, &origins, &destinations, &p).unwrap();
    let its: Vec<Vec<Itinerary>> = options
        .into_iter()
        .map(|v| v.into_iter().filter_map(|o| o.itinerary).collect())
        .collect();
    let (rides, named) = check_itineraries(&j, &its);
    assert!(rides > 50, "{rides} rides");
    assert_eq!(named, rides, "every ride names its trip");
}

#[test]
fn a_network_without_transit_has_empty_tables() {
    let Some(spo) = sample_data::spo() else {
        return;
    };
    let pbf = std::fs::read(format!("{spo}/spo_osm.pbf")).unwrap();
    let net = peabiru_core::build_from_bytes(&pbf, &[], &BuildOptions::default()).unwrap();
    let t = transit_patterns(&net, true).unwrap();
    assert!(t.patterns.pattern.is_empty() && t.pattern_stops.pattern.is_empty());
    assert!(t.trips.trip_id.is_empty());
    assert_eq!(t.stop_times, Some(Default::default()));
    assert_eq!(transit_patterns(&net, false).unwrap().stop_times, None);
    // street itineraries: nothing about rides, and the files as before
    let pts = spo_points(spo);
    let mut p = ItineraryParams::default();
    p.departure_time = 14 * 3600;
    let its = detailed_itineraries(&net, &pts[..5], &pts[5..10], &p).unwrap();
    its.iter()
        .flatten()
        .flat_map(|it| &it.legs)
        .for_each(check_street_leg);
    let ids: Vec<(String, String)> = (0..5).map(|i| (format!("o{i}"), format!("d{i}"))).collect();
    let points: Vec<_> = (0..5).map(|i| (pts[i], pts[5 + i])).collect();
    files_with_and_without(&ids, &points, &its);
}

/// The files of `write_itineraries_csv`, of `write_itineraries_csv_with`
/// without ride details (the same bytes) and with them (the same once the
/// seven columns are taken out).
fn files_with_and_without(ids: &[(String, String)], points: &[Pair], its: &[Vec<Itinerary>]) {
    let base = std::env::temp_dir().join(format!(
        "peabiru-ride-details-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    let dir = |name: &str| {
        let d = base.join(name);
        std::fs::create_dir_all(&d).unwrap();
        d.to_str().unwrap().to_string()
    };
    for (drop_geometry, osm_link_ids) in [(true, false), (false, false), (false, true)] {
        let tag = format!("{drop_geometry}{osm_link_ids}");
        let (old, plain, rides) = (
            dir(&format!("old{tag}")),
            dir(&format!("plain{tag}")),
            dir(&format!("rides{tag}")),
        );
        write_itineraries_csv(&old, ids, points, its, drop_geometry, osm_link_ids).unwrap();
        let mut columns = ItineraryColumns::default();
        columns.drop_geometry = drop_geometry;
        columns.osm_link_ids = osm_link_ids;
        write_itineraries_csv_with(&plain, ids, points, its, &columns).unwrap();
        columns.ride_details = true;
        write_itineraries_csv_with(&rides, ids, points, its, &columns).unwrap();
        let mut files = 0;
        for entry in std::fs::read_dir(&old).unwrap() {
            let name = entry.unwrap().file_name();
            let read = |d: &str| std::fs::read_to_string(std::path::Path::new(d).join(&name));
            let before = read(&old).unwrap();
            assert_eq!(before, read(&plain).unwrap());
            let with = read(&rides).unwrap();
            let header = with.lines().next().unwrap();
            let names: Vec<&str> = header.split(',').collect();
            let at = names.iter().position(|&c| c == "route").unwrap() + 1;
            assert_eq!(
                names[at..at + 7],
                [
                    "trip_id",
                    "pattern",
                    "direction_id",
                    "board_stop_id",
                    "alight_stop_id",
                    "board_stop_sequence",
                    "alight_stop_sequence"
                ]
            );
            assert_eq!(names.iter().filter(|&&c| c == "board_stop_id").count(), 1);
            if !osm_link_ids && drop_geometry {
                // no quoted field can hold a comma: take the columns out
                let cut: Vec<String> = with
                    .lines()
                    .map(|line| {
                        let mut f: Vec<&str> = line.split(',').collect();
                        f.drain(at..at + 7);
                        f.join(",")
                    })
                    .collect();
                let before: Vec<&str> = before.lines().collect();
                assert_eq!(cut, before);
            }
            files += 1;
        }
        assert!(files > 0);
    }
    let _ = std::fs::remove_dir_all(&base);
}

/// A small generator of the same numbers on every platform.
struct Lcg(u64);

impl Lcg {
    fn unit(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
}

#[test]
fn rides_of_scheduled_itineraries_join_the_tables() {
    let Some(poa) = sample_data::poa() else {
        return;
    };
    let net = build_from_dir(&poa, &BuildOptions::default()).unwrap();
    let j = joined(&net);
    check_tables(&net, &j);
    assert!(j.t.trips.frequency.iter().all(|&f| !f));
    assert!(j.t.patterns.shape_id.iter().any(Option::is_some));
    assert!(j.t.pattern_stops.shape_dist.iter().any(Option::is_some));

    // pairs between the stops' places, moved a little
    let stops = transit_stops(&net);
    let places: Vec<(f64, f64)> = stops
        .lat
        .iter()
        .zip(&stops.lon)
        .filter_map(|(lat, lon)| Some(((*lat)?, (*lon)?)))
        .collect();
    let mut rng = Lcg(2026);
    let mut place = || {
        let (lat, lon) = places[(rng.unit() * places.len() as f64) as usize];
        (
            lat + (rng.unit() - 0.5) * 0.004,
            lon + (rng.unit() - 0.5) * 0.004,
        )
    };
    let n = 300;
    let origins: Vec<(f64, f64)> = (0..n).map(|_| place()).collect();
    let destinations: Vec<(f64, f64)> = (0..n).map(|_| place()).collect();
    let ids: Vec<(String, String)> = (0..n).map(|i| (format!("o{i}"), format!("d{i}"))).collect();
    let points: Vec<_> = origins
        .iter()
        .copied()
        .zip(destinations.iter().copied())
        .collect();

    // the sample's feeds only have service in the afternoon
    for (departure, router) in [
        (14 * 3600, 0),
        (15 * 3600 + 1800, 0),
        (14 * 3600 + 900, 1),
        (15 * 3600, 2),
    ] {
        let mut p = ItineraryParams::default();
        p.transit_modes = TransitMode::ALL.to_vec();
        p.date = 20190513;
        p.departure_time = departure;
        p.time_window = 30;
        match router {
            // the fastest-trip router
            0 => {}
            // the multi-criteria router, with alternatives
            1 => {
                p.shortest_path = false;
                p.time_window = 5;
            }
            // the multi-criteria router after the fastest-trip router
            _ => p.fail_fast_raptor = true,
        }
        let its = detailed_itineraries(&net, &origins, &destinations, &p).unwrap();
        let (rides, named) = check_itineraries(&j, &its);
        assert!(
            rides > 150,
            "{rides} rides at {departure} with router {router}"
        );
        assert_eq!(named, rides, "every ride names its trip (router {router})");
        if router == 0 && departure == 14 * 3600 {
            files_with_and_without(&ids, &points, &its);
        }
    }
}
