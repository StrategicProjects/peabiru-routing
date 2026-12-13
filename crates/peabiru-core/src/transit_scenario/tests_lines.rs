//! New stops, new routes and trips sent another way, against networks
//! built from feeds with the same changes written into them: on the
//! hand-made feed, where every time is known, and on the samples.
//!
//! The feeds are rewritten from the tables of the scenario network (the
//! stops, routes, trips, stop times, periods and shapes that are new or
//! changed), so what is compared is everything a build makes of them:
//! the links of the stops to the streets, the walking tables, the
//! transfers, and every routing function. The times and the stops the
//! modifications give are checked apart, by hand.

#![allow(
    clippy::field_reassign_with_default,
    clippy::type_complexity,
    clippy::too_many_arguments
)]

use super::street_path::PathFinder;
use super::tests::{
    base, build, build_zip, feed_zip, hand_points, hms, period, routing, table_trips, unzip, Csv,
    Sample, TableTrip, H, LAT0, LON0, M, MONDAY, STEP,
};
use super::*;
use crate::street::flags::{ALLOWS_CAR, LINK};
use crate::street::link::Split;
use crate::street::StreetNetwork;
use crate::transit::matrix::TransitData;
use crate::transit::walk;
use crate::{
    apply_transit_scenario, transit_patterns, transit_scenario_summary, transit_stops,
    transit_supply, Mode, Network, RouteParams, TransitParams, TransitPatterns,
};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt::Write as _;

// ---------------------------------------------------------------------
// The feeds a scenario stands for

/// What the trips a scenario moved are named with in the rewritten
/// feeds, before their id (see [`rebuilt_feeds`]).
const LAST: &str = "~~";

/// The feed of a stop or pattern, from the prefix of a stop id.
fn feed_of(feed_ids: &[String], stop_id: &str) -> usize {
    (0..feed_ids.len())
        .filter(|&f| stop_id.starts_with(&format!("{}:", feed_ids[f])))
        .max_by_key(|&f| feed_ids[f].len())
        .unwrap_or_else(|| panic!("stop {stop_id} of no feed"))
}

/// The stop ids of each pattern, and whether they can be boarded and
/// left.
fn calls(t: &TransitPatterns) -> Vec<Vec<(String, bool, bool)>> {
    let mut out = vec![Vec::new(); t.patterns.pattern.len()];
    let s = &t.pattern_stops;
    for k in 0..s.pattern.len() {
        out[s.pattern[k] as usize].push((s.stop_id[k].clone(), s.pickup[k], s.dropoff[k]));
    }
    out
}

fn ensure_col(csv: &mut Csv, name: &str) -> usize {
    if let Some(k) = csv.header.iter().position(|h| h.trim() == name) {
        return k;
    }
    csv.header.push(name.to_string());
    for r in &mut csv.rows {
        r.push(String::new());
    }
    csv.header.len() - 1
}

/// The id a trip made by a modification was made from.
fn model(id: &str) -> String {
    let mut id = id;
    while let Some((head, tail)) = id.rsplit_once(':') {
        let number = tail.len() > 1 && tail[1..].chars().all(|c| c.is_ascii_digit());
        if !(number && ["s", "a", "r"].iter().any(|l| tail.starts_with(l))) {
            break;
        }
        id = head;
    }
    id.to_string()
}

/// The feeds of `orig` with what `scen` has that it has not: the new
/// stops (in the feed their id names), routes and services, and the
/// trips that are new or changed, with their stop times, periods and
/// shapes. The trips `scen` no longer has are taken out.
///
/// The trips written whole (new ones, and those on other stops) are
/// named with [`LAST`] before their id, so that a build, which numbers
/// the patterns in the order of the trip ids, makes their patterns after
/// the others, as a scenario does. The numbers do not change the
/// timetable, but the departures drawn at random for frequency trips
/// follow them.
fn rebuilt_feeds(
    feeds: &[(String, Vec<u8>)],
    orig: &Network,
    scen: &Network,
) -> Vec<(String, Vec<u8>)> {
    let feed_ids = orig.layer().feed_ids().to_vec();
    let (l0, l1) = (orig.layer(), scen.layer());
    let (t0, t1) = (
        transit_patterns(orig, true).unwrap(),
        transit_patterns(scen, true).unwrap(),
    );
    let (calls0, calls1) = (calls(&t0), calls(&t1));
    let (before, after) = (table_trips(&t0), table_trips(&t1));
    let feed_of_pattern = |c: &[Vec<(String, bool, bool)>], p: u32| -> usize {
        feed_of(&feed_ids, &c[p as usize][0].0)
    };
    let strip = |f: usize, id: &str| id[feed_ids[f].len() + 1..].to_string();
    let old: BTreeMap<(usize, String), &TableTrip> = before
        .iter()
        .map(|x| ((feed_of_pattern(&calls0, x.pattern), x.id.clone()), x))
        .collect();
    let new: BTreeMap<(usize, String), &TableTrip> = after
        .iter()
        .map(|x| ((feed_of_pattern(&calls1, x.pattern), x.id.clone()), x))
        .collect();
    assert_eq!(new.len(), after.len(), "trip ids are not unique in a feed");
    let shape_of = |l: &TransitLayer, p: u32| l.pattern_shape[p as usize];
    let old_shapes: HashSet<&String> = l0.shape_ids.iter().collect();
    feeds
        .iter()
        .enumerate()
        .map(|(f, (name, bytes))| {
            let mut files = unzip(bytes);
            let gone: HashSet<&String> = old
                .keys()
                .filter(|k| k.0 == f && !new.contains_key(*k))
                .map(|k| &k.1)
                .collect();
            // the trips to write: new ones, and those on other stops
            let mut moved: Vec<&TableTrip> = Vec::new();
            // those with other times or periods on the same stops
            let mut retimed: HashMap<&String, &TableTrip> = HashMap::new();
            for (k, x) in new.iter().filter(|(k, _)| k.0 == f) {
                match old.get(k) {
                    Some(o) if calls0[o.pattern as usize] == calls1[x.pattern as usize] => {
                        if o.arrivals != x.arrivals
                            || o.departures != x.departures
                            || o.periods != x.periods
                        {
                            retimed.insert(&x.id, x);
                        }
                    }
                    _ => moved.push(x),
                }
            }
            let moved_ids: HashSet<&String> = moved.iter().map(|x| &x.id).collect();
            for file in ["frequencies.txt", "shapes.txt", "calendar.txt"] {
                if !files.iter().any(|(n, _)| n == file) {
                    let header: &[u8] = match file {
                        "frequencies.txt" => b"trip_id,start_time,end_time,headway_secs\n",
                        "shapes.txt" => b"shape_id,shape_pt_lat,shape_pt_lon,shape_pt_sequence\n",
                        _ => {
                            b"service_id,monday,tuesday,wednesday,thursday,friday,saturday,\
sunday,start_date,end_date\n"
                        }
                    };
                    files.push((file.to_string(), header.to_vec()));
                }
            }
            // the services the feed has
            let mut services: HashSet<String> = HashSet::new();
            for (file, data) in &files {
                if file == "calendar.txt" || file == "calendar_dates.txt" {
                    let csv = Csv::parse(data);
                    let id = csv.col("service_id");
                    services.extend(csv.rows.iter().map(|r| r[id].clone()));
                }
            }
            for (file, data) in &mut files {
                match file.as_str() {
                    "stops.txt" => {
                        let mut csv = Csv::parse(data);
                        let (id, lat, lon) =
                            (csv.col("stop_id"), csv.col("stop_lat"), csv.col("stop_lon"));
                        let name = ensure_col(&mut csv, "stop_name");
                        for s in l0.stop_ids.len()..l1.stop_ids.len() {
                            if feed_of(&feed_ids, &l1.stop_ids[s]) != f {
                                continue;
                            }
                            let mut r = vec![String::new(); csv.header.len()];
                            r[id] = strip(f, &l1.stop_ids[s]);
                            r[lat] = format!("{:?}", l1.stop_lat[s]);
                            r[lon] = format!("{:?}", l1.stop_lon[s]);
                            r[name] = l1.stop_names[s].clone().unwrap_or_default();
                            csv.rows.push(r);
                        }
                        *data = csv.text();
                    }
                    "routes.txt" => {
                        let mut csv = Csv::parse(data);
                        let (id, kind) = (csv.col("route_id"), csv.col("route_type"));
                        let short = ensure_col(&mut csv, "route_short_name");
                        let agency = ensure_col(&mut csv, "agency_id");
                        let mut have: HashSet<String> =
                            csv.rows.iter().map(|r| r[id].clone()).collect();
                        for x in &moved {
                            let info = &l1.routes[l1.pattern_route[x.pattern as usize] as usize];
                            if !have.insert(info.route_id.clone()) {
                                continue;
                            }
                            let mut r = vec![String::new(); csv.header.len()];
                            r[id] = info.route_id.clone();
                            r[kind] = info.route_type.to_string();
                            r[short] = info.short_name.clone().unwrap_or_default();
                            r[agency] = info.agency_id.clone().unwrap_or_default();
                            csv.rows.push(r);
                        }
                        *data = csv.text();
                    }
                    "calendar.txt" => {
                        let mut csv = Csv::parse(data);
                        let id = csv.col("service_id");
                        let days = [
                            "monday",
                            "tuesday",
                            "wednesday",
                            "thursday",
                            "friday",
                            "saturday",
                            "sunday",
                        ]
                        .map(|d| csv.col(d));
                        let (start, end) = (csv.col("start_date"), csv.col("end_date"));
                        for x in &moved {
                            if !services.insert(x.service.clone()) {
                                continue;
                            }
                            let s = l1.service_ids.iter().position(|s| *s == x.service).unwrap();
                            let (week, first, last) = l1.services[s].calendar.unwrap();
                            let mut r = vec![String::new(); csv.header.len()];
                            r[id] = x.service.clone();
                            for (d, &col) in days.iter().enumerate() {
                                r[col] = u8::from(week[d]).to_string();
                            }
                            r[start] = first.to_string();
                            r[end] = last.to_string();
                            csv.rows.push(r);
                        }
                        *data = csv.text();
                    }
                    "trips.txt" => {
                        let mut csv = Csv::parse(data);
                        let id = csv.col("trip_id");
                        let (route, service) = (csv.col("route_id"), csv.col("service_id"));
                        let direction = ensure_col(&mut csv, "direction_id");
                        let shape = ensure_col(&mut csv, "shape_id");
                        csv.rows.retain(|r| !gone.contains(&r[id]));
                        for x in &moved {
                            let p = x.pattern as usize;
                            let at = csv.rows.iter().position(|r| r[id] == x.id);
                            let mut r = match at {
                                Some(k) => csv.rows[k].clone(),
                                None => match csv.rows.iter().find(|r| r[id] == model(&x.id)) {
                                    Some(m) => m.clone(),
                                    None => {
                                        let mut r = vec![String::new(); csv.header.len()];
                                        r[route] = t1.patterns.route_id[p].clone();
                                        r[service] = x.service.clone();
                                        r[direction] =
                                            x.direction.map_or(String::new(), |d| d.to_string());
                                        r
                                    }
                                },
                            };
                            r[id] = format!("{LAST}{}", x.id);
                            r[shape] = t1.patterns.shape_id[p].clone().unwrap_or_default();
                            match at {
                                Some(k) => csv.rows[k] = r,
                                None => csv.rows.push(r),
                            }
                        }
                        *data = csv.text();
                    }
                    "stop_times.txt" => {
                        let mut csv = Csv::parse(data);
                        let (id, seq) = (csv.col("trip_id"), csv.col("stop_sequence"));
                        let (arr, dep) = (csv.col("arrival_time"), csv.col("departure_time"));
                        let stop = csv.col("stop_id");
                        let pick = ensure_col(&mut csv, "pickup_type");
                        let drop = ensure_col(&mut csv, "drop_off_type");
                        let dist = ensure_col(&mut csv, "shape_dist_traveled");
                        csv.rows
                            .retain(|r| !gone.contains(&r[id]) && !moved_ids.contains(&r[id]));
                        // the trips with other times, on their rows
                        let mut rows_of: HashMap<String, Vec<usize>> = HashMap::new();
                        for (k, r) in csv.rows.iter().enumerate() {
                            if retimed.contains_key(&r[id]) {
                                rows_of.entry(r[id].clone()).or_default().push(k);
                            }
                        }
                        for (trip, mut rows) in rows_of {
                            let x = retimed[&trip];
                            rows.sort_by_key(|&k| csv.rows[k][seq].trim().parse::<i64>().unwrap());
                            assert_eq!(rows.len(), x.arrivals.len());
                            let base = if x.frequency { 5 * H } else { 0 };
                            for (n, k) in rows.into_iter().enumerate() {
                                csv.rows[k][arr] = hms(base + x.arrivals[n]);
                                csv.rows[k][dep] = hms(base + x.departures[n]);
                            }
                        }
                        for x in &moved {
                            let p = x.pattern as usize;
                            // where the stops are along a shape the
                            // scenario made: at whole points of it
                            let cuts = shape_of(l1, x.pattern).and_then(|_| {
                                let made =
                                    !old_shapes.contains(t1.patterns.shape_id[p].as_ref().unwrap());
                                assert!(
                                    made,
                                    "a trip moved to a pattern drawn along a shape of the feed"
                                );
                                l1.pattern_shape_cuts[p].as_ref()
                            });
                            let base = if x.frequency { 5 * H } else { 0 };
                            for (n, (stop_id, pickup, dropoff)) in calls1[p].iter().enumerate() {
                                let mut r = vec![String::new(); csv.header.len()];
                                r[id] = format!("{LAST}{}", x.id);
                                r[arr] = hms(base + x.arrivals[n]);
                                r[dep] = hms(base + x.departures[n]);
                                r[stop] = strip(f, stop_id);
                                r[seq] = (n + 1).to_string();
                                r[pick] = u8::from(!pickup).to_string();
                                r[drop] = u8::from(!dropoff).to_string();
                                if let Some(c) = cuts {
                                    assert_eq!(c[n].1, 0.0);
                                    r[dist] = c[n].0.to_string();
                                }
                                csv.rows.push(r);
                            }
                        }
                        *data = csv.text();
                    }
                    "frequencies.txt" => {
                        let mut csv = Csv::parse(data);
                        let id = csv.col("trip_id");
                        let (start, end, headway) = (
                            csv.col("start_time"),
                            csv.col("end_time"),
                            csv.col("headway_secs"),
                        );
                        let exact = ensure_col(&mut csv, "exact_times");
                        csv.rows.retain(|r| {
                            !gone.contains(&r[id])
                                && !moved_ids.contains(&r[id])
                                && !retimed.contains_key(&r[id])
                        });
                        let mut all: Vec<(&TableTrip, &str)> =
                            moved.iter().map(|x| (*x, LAST)).collect();
                        all.extend(retimed.values().map(|x| (*x, "")));
                        all.sort_by_key(|x| &x.0.id);
                        for (x, last) in all {
                            for p in &x.periods {
                                let mut r = vec![String::new(); csv.header.len()];
                                r[id] = format!("{last}{}", x.id);
                                r[start] = hms(p.0);
                                r[end] = hms(p.1);
                                r[headway] = p.2.to_string();
                                r[exact] = u8::from(p.3).to_string();
                                csv.rows.push(r);
                            }
                        }
                        *data = csv.text();
                    }
                    "shapes.txt" => {
                        let mut csv = Csv::parse(data);
                        let (id, seq) = (csv.col("shape_id"), csv.col("shape_pt_sequence"));
                        let (lat, lon) = (csv.col("shape_pt_lat"), csv.col("shape_pt_lon"));
                        let dist = ensure_col(&mut csv, "shape_dist_traveled");
                        let mut written = HashSet::new();
                        for x in &moved {
                            let Some(s) = shape_of(l1, x.pattern) else {
                                continue;
                            };
                            if !written.insert(s) {
                                continue;
                            }
                            for (n, p) in l1.shapes[s as usize].iter().enumerate() {
                                let mut r = vec![String::new(); csv.header.len()];
                                r[id] = l1.shape_ids[s as usize].clone();
                                r[lon] = format!("{:?}", p[0]);
                                r[lat] = format!("{:?}", p[1]);
                                r[seq] = (n + 1).to_string();
                                r[dist] = n.to_string();
                                csv.rows.push(r);
                            }
                        }
                        *data = csv.text();
                    }
                    _ => {}
                }
            }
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

// ---------------------------------------------------------------------
// What is compared

/// The timetable of a network without its pattern numbers, which a build
/// gives in the order of the trip ids: the stops, then the patterns that
/// have trips, each with its line and its trips, in the order of their
/// route and stops; and for each pattern of the network its place in
/// that order.
fn timetable(net: &Network) -> (String, Vec<Option<u32>>) {
    let t = transit_patterns(net, true).unwrap();
    let routes = crate::transit_routes(net).unwrap();
    let stops = calls(&t);
    let trips = table_trips(&t);
    let mut dists: Vec<Vec<Option<f64>>> = vec![Vec::new(); stops.len()];
    for k in 0..t.pattern_stops.pattern.len() {
        dists[t.pattern_stops.pattern[k] as usize].push(t.pattern_stops.shape_dist[k]);
    }
    let mut rows: Vec<(String, usize)> = Vec::new();
    for p in 0..stops.len() {
        let mine: Vec<&TableTrip> = trips.iter().filter(|x| x.pattern as usize == p).collect();
        if mine.is_empty() {
            continue;
        }
        let mut text = format!(
            "{} {:?}\n {:?} {} {:?} {:?}\n {:?} {:?} {:?} {:?} {:?}\n {:?}\n",
            t.patterns.route_id[p],
            stops[p],
            t.patterns.direction_id[p],
            t.patterns.mode[p],
            t.patterns.shape_id[p],
            dists[p],
            routes.agency_id[p],
            routes.agency_name[p],
            routes.short_name[p],
            routes.long_name[p],
            routes.mode[p],
            routes.geometry(p),
        );
        for x in mine {
            writeln!(
                text,
                " {} {} {:?} {:?} {:?} {:?} {}",
                x.id, x.service, x.direction, x.arrivals, x.departures, x.periods, x.frequency
            )
            .unwrap();
        }
        rows.push((text, p));
    }
    rows.sort();
    let mut rank = vec![None; stops.len()];
    for (k, (_, p)) in rows.iter().enumerate() {
        rank[*p] = Some(k as u32);
    }
    let mut out = format!("{:?}\n", transit_stops(net));
    for (text, _) in &rows {
        out += text;
    }
    // the supply by route and direction, in the order of the routes'
    // names (a build puts the routes in the order of their first trip)
    let s = transit_supply(net, MONDAY, &Default::default()).unwrap();
    let direction = s.direction_id.as_ref().unwrap();
    let mut supply: Vec<String> = (0..s.route_id.len())
        .map(|k| {
            format!(
                "{} {:?} {:?} {} {} {} {} {} {} {} {:?} {:?} {} {} {} {:?} {:?} {} {:?} {:?} {:?} {:?}\n",
                s.route_id[k],
                direction[k],
                s.route_short_name[k],
                s.mode[k],
                s.band[k],
                s.band_start[k],
                s.band_end[k],
                s.trips[k],
                s.first_departure[k],
                s.last_departure[k],
                s.headway_mean[k],
                s.headway_max[k],
                s.running_time_median[k],
                s.running_time_p10[k],
                s.running_time_p90[k],
                s.distance[k],
                s.speed_kmh[k],
                s.vehicle_hours[k],
                s.vehicle_km[k],
                s.cycle_time[k],
                s.vehicles[k],
                s.cycle_assumed[k],
            )
        })
        .collect();
    supply.sort();
    out.extend(supply);
    (out.replace(LAST, ""), rank)
}

/// `text` with the pattern numbers of rides (`pattern: Some(n)`) given
/// by `rank`.
fn ranked(text: &str, rank: &[Option<u32>]) -> String {
    let key = "pattern: Some(";
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(key) {
        let from = at + key.len();
        let digits = rest[from..]
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(rest.len() - from);
        out += &rest[..from];
        let n: usize = rest[from..from + digits].parse().unwrap();
        write!(
            out,
            "#{}",
            rank[n].expect("a ride on a pattern without trips")
        )
        .unwrap();
        rest = &rest[from + digits..];
    }
    out + rest
}

/// What the routing functions return on `net` between `pts` at `time`:
/// those of the stage 1 tests (matrix, expanded matrix, itineraries,
/// trip options), the same with a slow walk (so that vehicles are worth
/// waiting for on a small network), accessibility, the travel time
/// surface, and the street functions that read the links of the stops.
/// In two parts: what draws the departures of frequency trips at random
/// on a network that has them, and what does not.
fn routes_found(net: &Network, pts: &[(f64, f64)], time: i32, threads: usize) -> (String, String) {
    let (_, rank) = timetable(net);
    let (mut drawn, mut fixed) = (String::new(), String::new());
    let text = ranked(&routing(net, pts, MONDAY, time, threads), &rank).replace(LAST, "");
    for line in text.lines() {
        let to = if line.starts_with("matrix:") || line.starts_with("expanded:") {
            &mut drawn
        } else {
            &mut fixed
        };
        writeln!(to, "{line}").unwrap();
    }
    let mut tp = TransitParams::default();
    tp.date = MONDAY;
    tp.departure_time = time;
    tp.time_window = 30;
    tp.percentiles = vec![50];
    tp.seed = Some(7);
    tp.n_threads = threads;
    tp.max_trip_duration = 120;
    tp.walk_speed = 1.5;
    tp.max_walk_time = 40;
    let jobs = vec![
        vec![1.0; pts.len()],
        (0..pts.len()).map(|k| k as f64).collect(),
    ];
    let dest = crate::Destinations::new(pts, &jobs);
    let mut ap = crate::AccessibilityParams::default();
    ap.cutoffs = vec![20, 45];
    let acc = crate::transit_accessibility(net, pts, &dest, &tp, &ap);
    writeln!(drawn, "accessibility: {acc:?}").unwrap();
    let surface = crate::transit_travel_time_surface(net, &pts[..2.min(pts.len())], &tp, 10);
    writeln!(drawn, "surface: {surface:?}").unwrap();
    let slow = crate::expanded_travel_time_matrix(net, pts, pts, &tp);
    writeln!(drawn, "slow: {slow:?}").unwrap();
    let mut ip = crate::ItineraryParams::default();
    ip.date = MONDAY;
    ip.departure_time = time;
    ip.time_window = 30;
    ip.max_trip_duration = 120;
    ip.walk_speed = 1.5;
    ip.max_walk_time = 40;
    ip.n_threads = threads;
    ip.shortest_path = false;
    let n = pts.len();
    let from: Vec<(f64, f64)> = (0..n).flat_map(|i| vec![pts[i]; n]).collect();
    let to: Vec<(f64, f64)> = (0..n).flat_map(|_| pts.to_vec()).collect();
    let its = crate::detailed_itineraries(net, &from, &to, &ip);
    let its = ranked(&format!("{its:?}"), &rank).replace(LAST, "");
    writeln!(fixed, "slow itineraries: {its}").unwrap();
    let mut rp = RouteParams::default();
    rp.max_trip_duration = 60;
    for mode in [Mode::Walk, Mode::Car] {
        let m = crate::street_travel_time_matrix(net, pts, pts, mode, &rp);
        writeln!(fixed, "street: {m:?}").unwrap();
    }
    (drawn, fixed)
}

/// Where two texts first differ, for a message.
fn difference(a: &str, b: &str) -> String {
    for (x, y) in a.lines().zip(b.lines()) {
        if x != y {
            let at = x
                .bytes()
                .zip(y.bytes())
                .position(|(p, q)| p != q)
                .unwrap_or(0)
                .saturating_sub(200);
            let cut = |s: &str| s.chars().skip(at).take(600).collect::<String>();
            return format!("\n{}\n{}", cut(x), cut(y));
        }
    }
    "texts of different lengths".to_string()
}

/// The scenario `mods` of `orig`, checked against the network `build`
/// makes of the feeds rewritten: the same timetable, links, walking
/// tables and routes found, before and after saving, on 1 and 2 threads,
/// with `orig` untouched.
///
/// With `same_numbers`, the patterns of the build are in the order of
/// the scenario's, and everything is compared. Without (a scenario that
/// leaves a pattern without trips, which a build does not have: the
/// patterns after it are numbered one less), the departures drawn at
/// random for the frequency trips of a network that has them are other
/// draws, and what depends on them is left out.
fn check_as(
    orig: &Network,
    feeds: &[(String, Vec<u8>)],
    build: &dyn Fn(&[(String, Vec<u8>)]) -> Network,
    mods: &[TransitModification],
    pts: &[(f64, f64)],
    time: i32,
    what: &str,
    same_numbers: bool,
) -> Network {
    let before = (timetable(orig).0, routes_found(orig, pts, time, 2));
    let started = std::time::Instant::now();
    let scen = apply_transit_scenario(orig, mods).unwrap_or_else(|e| panic!("{what}: {e}"));
    let took = started.elapsed();
    let s = transit_scenario_summary(&scen);
    eprintln!(
        "{what}: applied in {took:.1?}; {:?} stops {:?} patterns {:?}, trips {:?} -> {:?}, departures {:?} -> {:?}",
        s.kind, s.stops_added, s.patterns, s.trips_before, s.trips_after, s.departures_before, s.departures_after
    );
    let rebuilt = build(&rebuilt_feeds(feeds, orig, &scen));
    let (a, b) = (timetable(&scen), timetable(&rebuilt));
    assert!(
        a.0 == b.0,
        "{what}: the timetable of the scenario is not that of the feeds: {}",
        difference(&a.0, &b.0)
    );
    // the patterns with trips, in the order of their numbers
    let live: Vec<u32> = a.1.iter().flatten().copied().collect();
    let built: Vec<u32> = b.1.iter().flatten().copied().collect();
    let numbered = live == built;
    assert!(
        numbered || !same_numbers,
        "{what}: the numbers of the patterns"
    );
    if !numbered {
        eprintln!("{what}: the patterns of the build are in another order");
    }
    // the same links to the streets, the same walking tables
    let (ls, lr) = (scen.layer(), rebuilt.layer());
    assert_eq!(*ls.stop_ids, *lr.stop_ids, "{what}: stop order");
    assert_eq!(*ls.stop_vertex, *lr.stop_vertex, "{what}: stop vertices");
    let (ss, sr) = (scen.street(), rebuilt.street());
    assert_eq!(ss.n_vertices(), sr.n_vertices(), "{what}: vertices");
    assert!(
        ss.pair_from == sr.pair_from
            && ss.pair_to == sr.pair_to
            && ss.pair_length_mm == sr.pair_length_mm
            && ss.pair_geom.len() == sr.pair_geom.len()
            && ss.v_lat == sr.v_lat
            && ss.v_lon == sr.v_lon
            && ss.edge_flags == sr.edge_flags
            && ss.edge_speed_cms == sr.edge_speed_cms
            && ss.out_offsets == sr.out_offsets
            && ss.out_edges == sr.out_edges
            && ss.in_edges == sr.in_edges
            && ss.geom == sr.geom,
        "{what}: the streets of the scenario are not those of the build"
    );
    let (ds, dr) = (
        scen.transit_pair().unwrap().1,
        rebuilt.transit_pair().unwrap().1,
    );
    assert!(
        *ds.trees == *dr.trees,
        "{what}: walking distances from the stops"
    );
    assert!(*ds.transfers == *dr.transfers, "{what}: transfers");
    // and what was not computed again is what would have been
    let whole = TransitData::new(ss, ls);
    assert!(*ds.trees == *whole.trees, "{what}: trees computed again");
    let all = numbered || !ls.has_frequencies();
    let found = routes_found(&scen, pts, time, 2);
    let rebuilt_found = routes_found(&rebuilt, pts, time, 2);
    assert!(
        found.1 == rebuilt_found.1,
        "{what}: the scenario routes differently from the feeds: {}",
        difference(&found.1, &rebuilt_found.1)
    );
    if all {
        assert!(
            found.0 == rebuilt_found.0,
            "{what}: the scenario draws differently from the feeds: {}",
            difference(&found.0, &rebuilt_found.0)
        );
    }
    assert!(
        found != before.1,
        "{what}: the scenario routes as the original"
    );
    assert!(
        routes_found(&scen, pts, time, 1) == found,
        "{what}: 1 thread and 2"
    );
    assert_eq!(timetable(orig).0, before.0, "{what}: the original changed");
    assert!(
        routes_found(orig, pts, time, 2) == before.1,
        "{what}: the original routes differently"
    );
    let back = Network::from_bytes(&scen.to_bytes()).unwrap();
    assert_eq!(timetable(&back).0, a.0, "{what}: saved");
    assert!(
        routes_found(&back, pts, time, 2) == found,
        "{what}: saved, routing"
    );
    assert_eq!(transit_scenario_summary(&back), s, "{what}: saved, summary");
    scen
}

fn check(
    orig: &Network,
    feeds: &[(String, Vec<u8>)],
    build: &dyn Fn(&[(String, Vec<u8>)]) -> Network,
    mods: &[TransitModification],
    pts: &[(f64, f64)],
    time: i32,
    what: &str,
) -> Network {
    check_as(orig, feeds, build, mods, pts, time, what, true)
}

// ---------------------------------------------------------------------
// The hand-made feed

fn hand() -> (Network, Vec<(String, Vec<u8>)>) {
    let feed = base();
    (
        build(&feed),
        vec![("hand.zip".to_string(), feed_zip(&feed))],
    )
}

fn hand_build(feeds: &[(String, Vec<u8>)]) -> Network {
    build_zip(&feeds[0].1)
}

/// A stop of the hand-made network, by its letter.
fn stop(letter: &str) -> String {
    format!("hand:{letter}")
}

/// A place on the grid of the hand-made network.
fn at(row: f64, col: f64) -> (f64, f64) {
    (LAT0 + row * STEP, LON0 + col * STEP)
}

/// A new stop of the hand-made network at a row and column of its grid,
/// named so that a build puts it after the stops of the feed.
fn new_stop(name: &str, row: f64, col: f64) -> NewStop {
    let (lat, lon) = at(row, col);
    NewStop::new(format!("hand:z{name}"), lat, lon)
}

/// The rows of the stop times of a trip: stop, arrival, departure.
fn stop_times(net: &Network, trip: &str) -> Vec<(String, i32, i32)> {
    let t = transit_patterns(net, true).unwrap();
    let stops = calls(&t);
    let x = table_trips(&t)
        .into_iter()
        .find(|x| x.id == trip)
        .unwrap_or_else(|| panic!("no trip {trip}"));
    (0..x.arrivals.len())
        .map(|k| {
            (
                stops[x.pattern as usize][k].0.clone(),
                x.arrivals[k],
                x.departures[k],
            )
        })
        .collect()
}

fn periods(net: &Network, trip: &str) -> Vec<(i32, i32, i32, bool)> {
    let t = transit_patterns(net, true).unwrap();
    table_trips(&t)
        .into_iter()
        .find(|x| x.id == trip)
        .unwrap()
        .periods
}

/// The travel time in minutes (median of the window) from point `i` to
/// point `j` at `time`, `None` when there is none within three hours.
fn minutes(net: &Network, pts: &[(f64, f64)], i: usize, j: usize, time: i32) -> Option<i32> {
    let mut tp = TransitParams::default();
    tp.date = MONDAY;
    tp.departure_time = time;
    tp.time_window = 30;
    tp.percentiles = vec![50];
    tp.seed = Some(1);
    tp.max_trip_duration = 180;
    tp.max_walk_time = 15;
    let m = crate::transit_travel_time_matrix(net, &pts[i..=i], &pts[j..=j], &tp).unwrap();
    m.get(0, 0)[0].map(|t| t as i32)
}

fn headways(list: &[(i32, i32, i32)]) -> Vec<HeadwayPeriod> {
    list.iter()
        .map(|&(s, e, h)| HeadwayPeriod::new(s, e, h))
        .collect()
}

fn row(net: &Network, k: usize) -> (String, String, u32, u32, u32, u32, u64, u64) {
    let s = transit_scenario_summary(net);
    (
        s.kind[k].clone(),
        s.route_id[k].clone(),
        s.patterns[k],
        s.stops_added[k],
        s.trips_before[k],
        s.trips_after[k],
        s.departures_before[k],
        s.departures_after[k],
    )
}

#[test]
fn a_new_route_between_two_stops_is_faster_than_the_old_way() {
    let (orig, feeds) = hand();
    let pts = hand_points();
    // from A straight to D in five minutes, every ten, from 6 to 8
    let m = TransitModification::add_route(
        "X9",
        [stop("A"), stop("D")],
        headways(&[(6 * H, 8 * H, 600)]),
        StretchTimes::Times(vec![300]),
    );
    let scen = check(&orig, &feeds, &hand_build, &[m], &pts, 6 * H, "a new route");
    assert_eq!(
        stop_times(&scen, "X9:1"),
        [(stop("A"), 0, 0), (stop("D"), 300, 300)]
    );
    assert_eq!(periods(&scen, "X9:1"), [(6 * H, 8 * H, 600, false)]);
    assert_eq!(
        row(&scen, 0),
        ("add_route".into(), "X9".into(), 1, 0, 0, 0, 0, 12)
    );
    // the streets and the walks from the stops are the original's; the
    // transfers are the scenario's own
    assert!(!scen.shares_streets_with(&orig));
    assert!(scen.shares_streets_and_trees_with(&orig));
    // R1 takes 28 min 45 s from A to D; the new route 5 min
    let (old, new) = (
        minutes(&orig, &pts, 0, 3, 6 * H + 30 * M).unwrap(),
        minutes(&scen, &pts, 0, 3, 6 * H + 30 * M).unwrap(),
    );
    assert!(new + 15 < old, "{old} min before, {new} min after");
    // outside its periods it changes nothing
    assert_eq!(
        minutes(&orig, &pts, 0, 3, 12 * H),
        minutes(&scen, &pts, 0, 3, 12 * H)
    );
    // the way back, as a second pattern of the route
    let mut back = TransitModification::add_route(
        "X9",
        [stop("D"), stop("A")],
        headways(&[(6 * H, 8 * H, 600)]),
        StretchTimes::Times(vec![300]),
    );
    let e = apply_transit_scenario(&scen, &[back.clone()]).unwrap_err();
    assert!(e.to_string().contains("needs a direction_id"), "{e}");
    back.direction_id = Some(1);
    let e = apply_transit_scenario(&scen, &[back.clone()]).unwrap_err();
    assert!(e.to_string().contains("needs a direction_id"), "{e}");
    let mut out = TransitModification::add_route(
        "X9",
        [stop("A"), stop("D")],
        headways(&[(6 * H, 8 * H, 600)]),
        StretchTimes::Times(vec![300]),
    );
    out.direction_id = Some(0);
    let both = check(
        &orig,
        &feeds,
        &hand_build,
        &[out, back],
        &pts,
        6 * H,
        "a new route, both ways",
    );
    assert_eq!(
        stop_times(&both, "X9:2"),
        [(stop("D"), 0, 0), (stop("A"), 300, 300)]
    );
    let t = transit_patterns(&both, false).unwrap();
    assert_eq!(t.patterns.direction_id[3..], [Some(0), Some(1)]);
}

#[test]
fn a_new_stop_where_there_was_no_service_is_reached() {
    let (orig, feeds) = hand();
    // a corner of the grid no line passes, a kilometre and a half from
    // every stop
    let mut pts = hand_points();
    pts.push(at(6.6, 0.5));
    let mods = [
        TransitModification::add_stops([new_stop("N", 6.5, 0.6)]),
        TransitModification::add_route(
            "X9",
            [stop("zN"), stop("C")],
            headways(&[(6 * H, 8 * H, 300)]),
            StretchTimes::Times(vec![240]),
        ),
    ];
    let scen = check(&orig, &feeds, &hand_build, &mods, &pts, 6 * H, "a new stop");
    assert_eq!(
        row(&scen, 0),
        ("add_stops".into(), "".into(), 0, 1, 0, 0, 0, 0)
    );
    assert_eq!(row(&scen, 1).7, 24);
    let stops = transit_stops(&scen);
    assert_eq!(stops.stop_id.len(), 5);
    assert_eq!(stops.stop_id[4], "hand:zN");
    assert!(stops.linked_to_street[4]);
    // its own streets and walking tables
    assert!(!scen.shares_streets_and_trees_with(&orig));
    assert_eq!(scen.street().n_vertices(), orig.street().n_vertices() + 2);
    // from the corner to C: on foot alone before (more than the 15
    // minutes of walk allowed: no trip), by the new line after
    assert_eq!(minutes(&orig, &pts, 4, 2, 6 * H + 30 * M), None);
    let new = minutes(&scen, &pts, 4, 2, 6 * H + 30 * M).unwrap();
    assert!(new < 25, "{new} min");
    // and the original has not learnt of the stop
    assert_eq!(transit_stops(&orig).stop_id.len(), 4);
    assert_eq!(minutes(&orig, &pts, 4, 2, 6 * H + 30 * M), None);
}

#[test]
fn a_new_way_that_passes_stops_by() {
    let (orig, feeds) = hand();
    let pts = hand_points();
    // the trips of R1 from A that leave from 6:30 to 7:15 go from A to C
    // in a quarter of an hour without calling at B
    let mut m = TransitModification::reroute(
        ["R1"],
        stop("A"),
        stop("C"),
        Vec::<String>::new(),
        StretchTimes::Times(vec![900]),
    );
    m = period(m, 6 * H + 30 * M, 7 * H + 15 * M);
    let scen = check(
        &orig,
        &feeds,
        &hand_build,
        &[m],
        &pts,
        6 * H + 30 * M,
        "skip",
    );
    let t3 = 6 * H + 40 * M;
    assert_eq!(
        stop_times(&scen, "T3"),
        [
            (stop("A"), t3, t3),
            (stop("C"), t3 + 900, t3 + 930),
            (stop("D"), t3 + 930 + 435, t3 + 930 + 435)
        ]
    );
    let t4 = 7 * H;
    assert_eq!(stop_times(&scen, "T4")[1], (stop("C"), t4 + 900, t4 + 930));
    // the others keep their four stops, and the pattern its number
    assert_eq!(stop_times(&scen, "T2").len(), 4);
    assert_eq!(stop_times(&scen, "T5").len(), 4);
    let t = transit_patterns(&scen, false).unwrap();
    assert_eq!(t.patterns.n_trips, [2, 4, 3, 2]);
    assert_eq!(t.patterns.n_stops, [2, 4, 4, 3]);
    assert_eq!(
        row(&scen, 0),
        ("reroute".into(), "R1".into(), 1, 0, 2, 2, 0, 0)
    );
    assert!(scen.shares_streets_and_trees_with(&orig));
    // a second modification on the same way joins the pattern
    let again = period(
        TransitModification::reroute(
            ["R1"],
            stop("A"),
            stop("C"),
            Vec::<String>::new(),
            StretchTimes::Times(vec![900]),
        ),
        6 * H,
        6 * H + 10 * M,
    );
    let two = apply_transit_scenario(&scen, &[again]).unwrap();
    let t = transit_patterns(&two, false).unwrap();
    assert_eq!(t.patterns.n_trips, [2, 3, 3, 3]);
}

#[test]
fn a_new_way_through_a_new_stop() {
    let (orig, feeds) = hand();
    let mut pts = hand_points();
    pts.push(at(4.4, 2.6));
    // every trip of R1 from A calls at a new stop between B and C
    let mut m = TransitModification::reroute(
        ["R1"],
        stop("B"),
        stop("C"),
        [stop("zV")],
        StretchTimes::Times(vec![200, 300]),
    );
    m.direction_id = Some(0);
    let TransitChange::Reroute { dwell, .. } = &mut m.change else {
        unreachable!()
    };
    *dwell = 20;
    let mods = [TransitModification::add_stops([new_stop("V", 4.5, 2.5)]), m];
    let scen = check(
        &orig,
        &feeds,
        &hand_build,
        &mods,
        &pts,
        6 * H,
        "via a new stop",
    );
    let t1 = 6 * H;
    // B is left at 6:11; 200 s to the new stop, 20 s there, 300 s to C,
    // where the trip stands its 30 s, and 7 min 15 s to D
    assert_eq!(
        stop_times(&scen, "T1"),
        [
            (stop("A"), t1, t1),
            (stop("B"), t1 + 600, t1 + 660),
            (stop("zV"), t1 + 860, t1 + 880),
            (stop("C"), t1 + 1180, t1 + 1210),
            (stop("D"), t1 + 1645, t1 + 1645)
        ]
    );
    // T3 took 12 minutes from B to C, and now takes what the others do
    let t3 = 6 * H + 40 * M;
    assert_eq!(
        stop_times(&scen, "T3")[3],
        (stop("C"), t3 + 1180, t3 + 1210)
    );
    // the Saturday trip too; the old pattern stays, without trips
    assert_eq!(stop_times(&scen, "Z1").len(), 5);
    let t = transit_patterns(&scen, false).unwrap();
    assert_eq!(t.patterns.n_trips, [2, 0, 3, 6]);
    assert_eq!(
        row(&scen, 1),
        ("reroute".into(), "R1".into(), 1, 0, 6, 6, 0, 0)
    );
    // then a change of stage 1 on the network with the new stop: it
    // holds that network's streets and tables
    let faster =
        apply_transit_scenario(&scen, &[TransitModification::adjust_speed(["R1"], 1.25)]).unwrap();
    assert!(faster.shares_streets_with(&scen));
    assert_eq!(transit_scenario_summary(&faster).len(), 3);
    assert_eq!(stop_times(&faster, "T1")[1].1, t1 + 480);
    // the same in one scenario
    let mut all = mods.to_vec();
    all.push(TransitModification::adjust_speed(["R1"], 1.25));
    let one = apply_transit_scenario(&orig, &all).unwrap();
    assert_eq!(timetable(&one).0, timetable(&faster).0);
}

#[test]
fn a_frequency_trip_sent_another_way_in_a_period_is_divided() {
    let (orig, feeds) = hand();
    let pts = hand_points();
    // R2 calls at B from 16:30 to 17:00
    let m = period(
        TransitModification::reroute(
            ["R2"],
            stop("A"),
            stop("C"),
            [stop("B")],
            StretchTimes::Times(vec![200, 300]),
        ),
        16 * H + 30 * M,
        17 * H,
    );
    let scen = check(
        &orig,
        &feeds,
        &hand_build,
        std::slice::from_ref(&m),
        &pts,
        16 * H + 30 * M,
        "a frequency trip divided",
    );
    assert_eq!(
        periods(&scen, "F1"),
        [
            (10 * H, 11 * H, 1200, true),
            (16 * H, 16 * H + 30 * M, 600, false),
            (17 * H, 18 * H, 600, false)
        ]
    );
    assert_eq!(
        periods(&scen, "F1:r1"),
        [(16 * H + 30 * M, 17 * H, 600, false)]
    );
    assert_eq!(
        stop_times(&scen, "F1:r1"),
        [
            (stop("A"), 0, 0),
            (stop("B"), 200, 200),
            (stop("C"), 500, 500)
        ]
    );
    assert_eq!(stop_times(&scen, "F1").len(), 2);
    assert_eq!(
        row(&scen, 0),
        ("reroute".into(), "R2".into(), 1, 0, 0, 0, 3, 3)
    );
    // the whole day: the trip moves whole, the scheduled one with it
    let mut whole = m;
    whole.start = None;
    whole.end = None;
    let scen = check(
        &orig,
        &feeds,
        &hand_build,
        &[whole],
        &pts,
        11 * H + 30 * M,
        "a frequency trip moved",
    );
    assert_eq!(periods(&scen, "F1").len(), 2);
    assert_eq!(stop_times(&scen, "F1").len(), 3);
    assert_eq!(
        stop_times(&scen, "G1")[1],
        (stop("B"), 12 * H + 200, 12 * H + 200)
    );
    let t = transit_patterns(&scen, false).unwrap();
    assert_eq!(t.patterns.n_trips, [0, 6, 3, 2]);
}

/// The shortest distance in millimetres between two places on the
/// streets cars may use, by relaxing every edge until nothing changes.
fn brute_force(net: &StreetNetwork, a: &Split, b: &Split) -> Option<i64> {
    let allows = |e: usize| net.edge_flags[e] & ALLOWS_CAR != 0 && net.edge_flags[e] & LINK == 0;
    let mut dist = vec![i64::MAX; net.n_vertices()];
    let (ea, eb) = (a.edge as usize, b.edge as usize);
    if allows(ea) {
        dist[a.vertex1 as usize] = i64::from(a.distance1_mm);
    }
    if allows(ea + 1) {
        let d = &mut dist[a.vertex0 as usize];
        *d = (*d).min(i64::from(a.distance0_mm));
    }
    loop {
        let mut changed = false;
        for e in (0..net.n_edges()).filter(|&e| allows(e)) {
            let (from, to) = (net.edge_from(e), net.edge_to(e));
            if dist[from] == i64::MAX {
                continue;
            }
            let d = dist[from] + i64::from(net.pair_length_mm[e / 2]);
            if d < dist[to] {
                dist[to] = d;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    let mut best: Option<i64> = None;
    let mut offer = |d: i64| best = Some(best.map_or(d, |b: i64| b.min(d)));
    if ea == eb {
        let along = i64::from(b.distance0_mm) - i64::from(a.distance0_mm);
        if (along >= 0 && allows(ea)) || (along <= 0 && allows(ea + 1)) {
            offer(along.abs());
        }
    }
    if allows(eb) && dist[b.vertex0 as usize] != i64::MAX {
        offer(dist[b.vertex0 as usize] + i64::from(b.distance0_mm));
    }
    if allows(eb + 1) && dist[b.vertex1 as usize] != i64::MAX {
        offer(dist[b.vertex1 as usize] + i64::from(b.distance1_mm));
    }
    best
}

/// The paths of the finder between `pairs` of places: the distance of
/// the brute force, along a line of that length from the one place to
/// the other.
fn paths_are_shortest(net: &StreetNetwork, places: &[(f64, f64)], what: &str) -> usize {
    let mut finder = PathFinder::new();
    let splits: Vec<Option<Split>> = places
        .iter()
        .map(|&(lat, lon)| finder.place(net, lat, lon))
        .collect();
    let mut found = 0;
    for (i, a) in splits.iter().enumerate() {
        for (j, b) in splits.iter().enumerate() {
            let (Some(a), Some(b)) = (a, b) else { continue };
            let path = finder.path(net, a, b);
            let brute = brute_force(net, a, b);
            assert_eq!(path.as_ref().map(|p| p.mm), brute, "{what}: {i} to {j}");
            let Some(path) = path else { continue };
            found += 1;
            let fixed = |lat: i32, lon: i32| [f64::from(lon) / 1e7, f64::from(lat) / 1e7];
            assert_eq!(path.points[0], fixed(a.fixed_lat, a.fixed_lon), "{what}");
            assert_eq!(
                *path.points.last().unwrap(),
                fixed(b.fixed_lat, b.fixed_lon),
                "{what}"
            );
            let metres: f64 = path
                .points
                .windows(2)
                .map(|w| crate::street::geom::haversine_m(w[0][1], w[0][0], w[1][1], w[1][0]))
                .sum();
            let mm = path.mm as f64 / 1000.0;
            assert!(
                (metres - mm).abs() <= 2.0 + 0.01 * mm,
                "{what}: {i} to {j}: a line of {metres} m for a path of {mm} m"
            );
        }
    }
    found
}

#[test]
fn times_from_a_speed_are_those_of_the_shortest_way_on_the_streets() {
    let (orig, feeds) = hand();
    let pts = hand_points();
    let grid: Vec<(f64, f64)> = [
        (0.5, 0.7),
        (2.5, 2.7),
        (4.5, 4.5),
        (6.3, 6.5),
        (3.1, 0.2),
        (0.0, 7.0),
    ]
    .iter()
    .map(|&(r, c)| at(r, c))
    .collect();
    assert_eq!(paths_are_shortest(orig.street(), &grid, "grid"), 36);
    // a line at 18 km/h from A to C by B: 5 m a second
    let mut m = TransitModification::add_route(
        "X9",
        [stop("A"), stop("B"), stop("C")],
        headways(&[(6 * H, 7 * H, 600), (7 * H, 9 * H, 1200)]),
        StretchTimes::Speed(18.0),
    );
    let TransitChange::AddRoute { dwell, .. } = &mut m.change else {
        unreachable!()
    };
    *dwell = 30;
    let scen = check(&orig, &feeds, &hand_build, &[m], &pts, 6 * H, "by speed");
    let mut finder = PathFinder::new();
    let net = orig.street();
    let place = |f: &mut PathFinder, k: usize| f.place(net, grid[k].0, grid[k].1).unwrap();
    let (a, b, c) = (
        place(&mut finder, 0),
        place(&mut finder, 1),
        place(&mut finder, 2),
    );
    let (ab, bc) = (
        brute_force(net, &a, &b).unwrap(),
        brute_force(net, &b, &c).unwrap(),
    );
    // two blocks north and two east, about 440 m of latitude and 385 of
    // longitude
    assert!((700_000..950_000).contains(&ab), "{ab} mm");
    let seconds = |mm: i64| ((mm as f64 / 5000.0) + 0.5).floor() as i32;
    let (t1, t2) = (seconds(ab), seconds(bc));
    assert_eq!(
        stop_times(&scen, "X9:1"),
        [
            (stop("A"), 0, 0),
            (stop("B"), t1, t1 + 30),
            (stop("C"), t1 + 30 + t2, t1 + 30 + t2)
        ]
    );
    assert_eq!(row(&scen, 0).7, 6 + 6);
    // the distances along the line are those of the paths
    let t = transit_patterns(&scen, false).unwrap();
    let d: Vec<f64> = (0..t.pattern_stops.pattern.len())
        .filter(|&k| t.pattern_stops.pattern[k] == 3)
        .map(|k| t.pattern_stops.shape_dist[k].unwrap())
        .collect();
    assert_eq!(d[0], 0.0);
    assert!((d[1] - ab as f64 / 1000.0).abs() < 2.0, "{d:?} {ab}");
    assert!((d[2] - (ab + bc) as f64 / 1000.0).abs() < 4.0, "{d:?} {bc}");
}

#[test]
fn what_cannot_be_added_is_an_error() {
    let (orig, _) = hand();
    let err = |mods: &[TransitModification]| -> String {
        apply_transit_scenario(&orig, mods).unwrap_err().to_string()
    };
    let route = |stops: &[&str], times: StretchTimes| {
        TransitModification::add_route(
            "X9",
            stops.iter().map(|s| s.to_string()),
            headways(&[(6 * H, 8 * H, 600)]),
            times,
        )
    };
    let ok = route(&["hand:A", "hand:D"], StretchTimes::Times(vec![300]));
    let with = |f: &dyn Fn(&mut TransitModification)| {
        let mut m = ok.clone();
        f(&mut m);
        m
    };
    let change = |f: &dyn Fn(&mut Vec<HeadwayPeriod>, &mut i32, &mut Option<String>)| {
        with(&|m| {
            let TransitChange::AddRoute {
                headways,
                dwell,
                service_id,
                ..
            } = &mut m.change
            else {
                unreachable!()
            };
            f(headways, dwell, service_id)
        })
    };
    let far = NewStop::new("far", LAT0 + 0.5, LON0);
    for (mods, said) in [
        (
            vec![TransitModification::add_stops([])],
            "no stop was given",
        ),
        (
            vec![TransitModification::add_stops([NewStop::new(
                "hand:A", LAT0, LON0,
            )])],
            "already has a stop with the stop_id 'hand:A'",
        ),
        (
            vec![TransitModification::add_stops([
                NewStop::new("n", LAT0, LON0),
                NewStop::new("n", LAT0, LON0),
            ])],
            "'n' is given twice",
        ),
        (
            vec![TransitModification::add_stops([NewStop::new(
                "n", 91.0, LON0,
            )])],
            "not a place",
        ),
        (
            vec![TransitModification::add_stops([NewStop::new(
                "n",
                f64::NAN,
                LON0,
            )])],
            "not a place",
        ),
        (
            vec![TransitModification::add_stops([far.clone()])],
            "stop 'far' (lat -29.5, lon -51.2) has no street that can be walked within 1.6 km",
        ),
        (
            vec![period(TransitModification::add_stops([far]), 0, 60)],
            "start does not apply",
        ),
        (
            vec![route(
                &["hand:A", "hand:D"],
                StretchTimes::Times(vec![300, 5]),
            )],
            "one time for each of the 1 stretches between stops, not 2",
        ),
        (
            vec![route(&["hand:A", "hand:D"], StretchTimes::Times(vec![0]))],
            "above 0, not 0",
        ),
        (
            vec![route(&["hand:A", "hand:D"], StretchTimes::Speed(0.0))],
            "speed must be a positive number of km/h, not 0",
        ),
        (
            vec![route(&["hand:A"], StretchTimes::Speed(20.0))],
            "at least 2 stops, not 1",
        ),
        (
            vec![route(&["hand:A", "hand:A"], StretchTimes::Speed(20.0))],
            "'hand:A' is given twice in a row",
        ),
        (
            vec![route(&["hand:A", "N1"], StretchTimes::Speed(20.0))],
            "no stop with the stop_id 'N1'",
        ),
        (
            vec![with(&|m| m.route_ids = vec!["R1".into()])],
            "already has a route with the route_id 'R1'",
        ),
        (
            vec![with(&|m| m.route_ids.push("X8".into()))],
            "one route_id, not 2",
        ),
        (vec![with(&|m| m.direction_id = Some(2))], "must be 0 or 1"),
        (
            vec![with(&|m| m.trip_ids = vec!["T1".into()])],
            "trip_id does not apply",
        ),
        (vec![change(&|h, _, _| h.clear())], "no headway was given"),
        (
            vec![change(&|h, _, _| h[0].headway = 0)],
            "above 0 seconds, not 0",
        ),
        (
            vec![change(&|h, _, _| h[0].end = h[0].start)],
            "must end after it starts",
        ),
        (
            vec![change(&|h, _, _| {
                h.push(HeadwayPeriod::new(7 * H, 9 * H, 300))
            })],
            "overlap: one ends at 08:00:00 and another starts at 07:00:00",
        ),
        (
            vec![change(&|_, d, _| *d = -1)],
            "dwell must not be negative",
        ),
        (
            vec![change(&|_, _, s| *s = Some("XX".into()))],
            "no service with the service_id 'XX'",
        ),
        (
            vec![ok.clone(), ok.clone()],
            "modification 2 (add_route): route 'X9' was added already",
        ),
        (
            vec![TransitModification::reroute(
                ["R1"],
                "hand:A",
                "hand:C",
                ["hand:Q"],
                StretchTimes::Times(vec![60, 60]),
            )],
            "no stop with the stop_id 'hand:Q'",
        ),
        (
            vec![TransitModification::reroute(
                ["R1"],
                "hand:A",
                "hand:C",
                ["hand:A"],
                StretchTimes::Times(vec![60, 60]),
            )],
            "'hand:A' is given twice in a row",
        ),
        (
            vec![TransitModification::reroute(
                ["R1"],
                "hand:A",
                "hand:C",
                Vec::<String>::new(),
                StretchTimes::Times(vec![60, 60]),
            )],
            "one time for each of the 1 stretches",
        ),
        (
            vec![TransitModification::reroute(
                ["R2"],
                "hand:B",
                "hand:C",
                Vec::<String>::new(),
                StretchTimes::Times(vec![60]),
            )],
            "no pattern of the trips selected calls at 'hand:B' and then at 'hand:C'",
        ),
        (
            vec![TransitModification::reroute(
                ["R9"],
                "hand:B",
                "hand:C",
                Vec::<String>::new(),
                StretchTimes::Times(vec![60]),
            )],
            "no route with the route_id 'R9'",
        ),
    ] {
        let e = err(&mods);
        assert!(e.contains(said), "{e}\n  does not say: {said}");
        assert!(e.starts_with("modification "), "{e}");
    }
    // the service of a route: one of the network's, or every day
    let saturdays = change(&|_, _, s| *s = Some("SA".into()));
    let scen = apply_transit_scenario(&orig, &[saturdays]).unwrap();
    let t = transit_patterns(&scen, false).unwrap();
    assert_eq!(t.trips.service_id.last().unwrap(), "SA");
    assert_eq!(scen.layer().n_services(), 2);
    let scen = apply_transit_scenario(&orig, &[ok]).unwrap();
    let t = transit_patterns(&scen, false).unwrap();
    assert_eq!(t.trips.service_id.last().unwrap(), "peabiru:every_day");
    let l = scen.layer();
    assert_eq!(l.n_services(), 3);
    assert_eq!(
        l.services[2].calendar,
        Some(([true; 7], 20190101, 20191231))
    );
    // a second route on every day uses the same service
    let mut other = route(&["hand:D", "hand:B"], StretchTimes::Speed(30.0));
    other.route_ids = vec!["X8".into()];
    let two = apply_transit_scenario(&scen, &[other]).unwrap();
    assert_eq!(two.layer().n_services(), 3);
    // every day from the first to the last of the network's: Sundays
    // too, on which no trip of the feed runs
    let (before, after) = (
        crate::transit_service_dates(&orig).unwrap(),
        crate::transit_service_dates(&two).unwrap(),
    );
    assert_eq!((before.len(), after.len()), (313, 365));
    assert_eq!((before[0], before[312]), (after[0], after[364]));
    assert_eq!(crate::transit_service_dates(&scen).unwrap(), after);
}

#[test]
fn the_caches_of_the_streets_are_not_those_of_the_original() {
    let (orig, feeds) = hand();
    let mut pts = hand_points();
    pts.push(at(6.6, 0.5));
    // hierarchies and grid links are kept with the original first
    let mut rp = RouteParams::default();
    rp.max_trip_duration = 60;
    rp.engine = crate::StreetEngine::Hierarchy;
    let street = |net: &Network| {
        let m = crate::street_travel_time_matrix(net, &pts, &pts, Mode::Walk, &rp).unwrap();
        let s =
            crate::street_travel_time_surface(net, &pts[4..], Mode::Walk, &rp, &[50], 11).unwrap();
        format!("{m:?} {s:?}")
    };
    let before = street(&orig);
    let mods = [TransitModification::add_stops([
        new_stop("N", 6.5, 0.6),
        new_stop("O", 3.5, 1.4),
    ])];
    let scen = apply_transit_scenario(&orig, &mods).unwrap();
    let rebuilt = hand_build(&rebuilt_feeds(&feeds, &orig, &scen));
    assert_eq!(street(&scen), street(&rebuilt));
    assert_eq!(street(&orig), before);
    // a clone of the scenario shares the scenario's
    assert_eq!(street(&scen.clone()), street(&rebuilt));
}

// ---------------------------------------------------------------------
// The samples

/// The stops of the last feed of a network that are linked to the
/// streets, and their places.
fn linked_stops(net: &Network) -> Vec<(String, f64, f64)> {
    let feed_ids = net.layer().feed_ids();
    let last = feed_ids.len() - 1;
    let s = transit_stops(net);
    (0..s.stop_id.len())
        .filter(|&k| s.linked_to_street[k] && feed_of(feed_ids, &s.stop_id[k]) == last)
        .map(|k| (s.stop_id[k].clone(), s.lat[k].unwrap(), s.lon[k].unwrap()))
        .collect()
}

/// `n` new stops of the last feed of a network, each a little way from
/// one of its stops, named so that a build puts them after the others.
fn new_stops(net: &Network, n: usize) -> Vec<NewStop> {
    let feed = net.layer().feed_ids().last().unwrap().clone();
    let stops = linked_stops(net);
    let step = (stops.len() / n).max(1);
    (0..n)
        .map(|k| {
            let (_, lat, lon) = &stops[(k * step + step / 2) % stops.len()];
            let mut s = NewStop::new(
                format!("{feed}:~new{k:03}"),
                lat + 0.0011 + 0.00001 * k as f64,
                lon - 0.0013,
            );
            s.stop_name = Some(format!("New stop {k}"));
            s
        })
        .collect()
}

/// A scenario on a sample: new stops, a new line at a speed through
/// stops of a pattern of its last feed and the new stops, and the trips
/// of that pattern's route sent through a new stop in a part of the day.
fn sample_scenario(net: &Network, n_stops: usize) -> (Vec<TransitModification>, Vec<(f64, f64)>) {
    let feed_ids = net.layer().feed_ids();
    let last = feed_ids.len() - 1;
    let t = transit_patterns(net, false).unwrap();
    let stops = calls(&t);
    let linked: HashMap<String, (f64, f64)> = linked_stops(net)
        .into_iter()
        .map(|(id, lat, lon)| (id, (lat, lon)))
        .collect();
    let new = new_stops(net, n_stops);
    // the bus pattern of the last feed with the most stops, all linked
    let p = (0..stops.len())
        .filter(|&p| {
            t.patterns.mode[p] == "BUS"
                && t.patterns.n_trips[p] > 0
                && feed_of(feed_ids, &stops[p][0].0) == last
                && stops[p].iter().all(|s| linked.contains_key(&s.0))
                && stops[p].iter().map(|s| &s.0).collect::<BTreeSet<_>>().len() == stops[p].len()
        })
        .max_by_key(|&p| (stops[p].len(), std::cmp::Reverse(p)))
        .expect("a bus pattern with linked stops");
    let ids: Vec<&String> = stops[p].iter().map(|s| &s.0).collect();
    let n = ids.len();
    assert!(n >= 6, "a pattern of {n} stops");
    // the line: a new stop, then every third stop of the pattern, and a
    // new stop in the middle
    let mut line: Vec<String> = vec![new[0].stop_id.clone()];
    line.extend(ids.iter().step_by(3).take(8).map(|s| s.to_string()));
    if new.len() > 1 {
        line.insert(line.len() / 2, new[1].stop_id.clone());
    }
    let mut route = TransitModification::add_route(
        "~line",
        line.clone(),
        headways(&[
            (6 * H, 9 * H, 300),
            (9 * H, 16 * H, 900),
            (16 * H, 20 * H, 400),
        ]),
        StretchTimes::Speed(22.5),
    );
    route.direction_id = Some(0);
    let TransitChange::AddRoute {
        dwell,
        route_short_name,
        ..
    } = &mut route.change
    else {
        unreachable!()
    };
    *dwell = 20;
    *route_short_name = Some("N1".into());
    let mut back_line = line.clone();
    back_line.reverse();
    let mut back = TransitModification::add_route(
        "~line",
        back_line,
        headways(&[(6 * H, 20 * H, 600)]),
        StretchTimes::Times((0..line.len() - 1).map(|k| 120 + 7 * k as i32).collect()),
    );
    back.direction_id = Some(1);
    let TransitChange::AddRoute {
        route_short_name, ..
    } = &mut back.change
    else {
        unreachable!()
    };
    *route_short_name = Some("N1".into());
    // the route of the pattern, from its second stop to its fifth by a
    // new stop, in the afternoon
    let via = new.last().unwrap().stop_id.clone();
    let mut reroute = TransitModification::reroute(
        [t.patterns.route_id[p].clone()],
        ids[1].clone(),
        ids[4].clone(),
        [via],
        StretchTimes::Times(vec![150, 170]),
    );
    reroute.start = Some(14 * H);
    reroute.end = Some(15 * H + 30 * M);
    let TransitChange::Reroute { dwell, .. } = &mut reroute.change else {
        unreachable!()
    };
    *dwell = 15;
    // and from its sixth stop on to the end at a speed, all day
    let skip = TransitModification::reroute(
        [t.patterns.route_id[p].clone()],
        ids[n - 4].clone(),
        ids[n - 1].clone(),
        Vec::<String>::new(),
        StretchTimes::Speed(30.0),
    );
    let mods = vec![
        TransitModification::add_stops(new.clone()),
        route,
        back,
        reroute,
        skip,
    ];
    // points by the stops of the line, of the pattern and the new stops
    let mut pts: Vec<(f64, f64)> = Vec::new();
    for id in line.iter().step_by(2).chain(ids.iter().copied().take(5)) {
        if let Some(&(lat, lon)) = linked.get(id) {
            pts.push((lat + 0.0004, lon - 0.0003));
        }
    }
    for s in new.iter().take(3) {
        pts.push((s.lat - 0.0002, s.lon + 0.0002));
    }
    pts.truncate(12);
    (mods, pts)
}

fn sample_check(sample: &Sample, orig: &Network, time: i32, what: &str) {
    let build = |feeds: &[(String, Vec<u8>)]| sample.build(feeds);
    let feeds: Vec<(String, Vec<u8>)> = {
        // in the order of the network's feeds
        let ids = orig.layer().feed_reports();
        ids.iter()
            .map(|r| {
                let name = r.file_name();
                sample.feeds.iter().find(|f| f.0 == name).unwrap().clone()
            })
            .collect()
    };
    let (mods, pts) = sample_scenario(orig, 3);
    assert!(pts.len() >= 8, "{what}: {} points", pts.len());
    // new stops and a new line, both ways: the patterns of a build are
    // numbered as the scenario's, and everything is the same
    check(
        orig,
        &feeds,
        &build,
        &mods[..3],
        &pts,
        time,
        &format!("{what}, a line"),
    );
    // new stops and trips sent other ways, one of them all day, which
    // leaves patterns without trips
    let ways = [mods[0].clone(), mods[3].clone(), mods[4].clone()];
    check_as(
        orig,
        &feeds,
        &build,
        &ways,
        &pts,
        time,
        &format!("{what}, ways"),
        false,
    );
    // all of it
    let scen = check_as(orig, &feeds, &build, &mods, &pts, time, what, false);
    let s = transit_scenario_summary(&scen);
    assert_eq!(s.stops_added, [3, 0, 0, 0, 0]);
    assert!(s.departures_after[1] > 0 && s.departures_after[2] > 0);
    assert!(
        s.trips_after[3] + s.departures_after[3] as u32 > 0,
        "{what}: reroute in a period"
    );
    // the modifications of stage 1 on it
    let faster = apply_transit_scenario(
        &scen,
        &[
            TransitModification::scale_frequency(["~line"], 2.0),
            TransitModification::adjust_speed(["~line"], 0.8),
        ],
    )
    .unwrap();
    assert!(faster.shares_streets_with(&scen));
    let build2 = |feeds: &[(String, Vec<u8>)]| sample.build(feeds);
    let rebuilt = build2(&rebuilt_feeds(&feeds, orig, &faster));
    assert_eq!(
        timetable(&faster).0,
        timetable(&rebuilt).0,
        "{what}: then stage 1"
    );
    assert!(
        routes_found(&faster, &pts, time, 2).1 == routes_found(&rebuilt, &pts, time, 2).1,
        "{what}: then stage 1, routes"
    );
    // without new stops: the streets and the trees are shared
    let lines: Vec<TransitModification> = mods[4..].to_vec();
    let no_stops = apply_transit_scenario(orig, &lines).unwrap();
    assert!(no_stops.shares_streets_and_trees_with(orig));
    // what it costs
    for n in [1, 50] {
        let stops = TransitModification::add_stops(new_stops(orig, n));
        let started = std::time::Instant::now();
        let with = apply_transit_scenario(orig, &[stops]).unwrap();
        let took = started.elapsed();
        let d = with.transit_pair().unwrap().1;
        let old = orig.transit_pair().unwrap().1;
        let again = (0..old.trees.len())
            .filter(|&s| old.trees[s] != d.trees[s])
            .count();
        eprintln!(
            "{what}: {n} new stops applied in {took:.1?}; {again} of {} trees changed",
            old.trees.len()
        );
        let whole = TransitData::new(with.street(), with.layer());
        assert!(*d.trees == *whole.trees && *d.transfers == *whole.transfers);
    }
    let started = std::time::Instant::now();
    let whole = TransitData::new(orig.street(), orig.layer());
    eprintln!(
        "{what}: every walking table computed again in {:.1?}",
        started.elapsed()
    );
    drop(whole);
    let started = std::time::Instant::now();
    let _ = walk::find_transfers(orig.layer(), &orig.transit_pair().unwrap().1.trees);
    eprintln!("{what}: transfers found again in {:.1?}", started.elapsed());
}

#[test]
fn sao_paulo_against_rewritten_feeds_with_new_stops_and_lines() {
    let Some(dir) = crate::sample_data::spo() else {
        return;
    };
    let sample = Sample::read(dir);
    let stops = linked_stops(&sample.net);
    let places: Vec<(f64, f64)> = stops
        .iter()
        .step_by((stops.len() / 7).max(1))
        .take(7)
        .map(|s| (s.1, s.2))
        .collect();
    let found = paths_are_shortest(sample.net.street(), &places, "sao paulo");
    assert!(found > 20, "{found} paths between {} places", places.len());
    sample_check(&sample, &sample.net, 7 * H, "sao paulo");
}

#[test]
fn porto_alegre_against_rewritten_feeds_with_new_stops_and_lines() {
    let Some(dir) = crate::sample_data::poa() else {
        return;
    };
    let sample = Sample::read(&dir);
    // the feed of the buses last, so that the new stops can be its own
    let mut feeds = sample.feeds.clone();
    feeds.sort_by_key(|f| sample_is_bus(&f.1));
    let orig = sample.build(&feeds);
    sample_check(&sample, &orig, 14 * H + 30 * M, "porto alegre");
}

/// Whether a feed has bus routes.
fn sample_is_bus(zip: &[u8]) -> bool {
    let files = unzip(zip);
    let routes = Csv::parse(&files.iter().find(|f| f.0 == "routes.txt").unwrap().1);
    let kind = routes.col("route_type");
    routes.rows.iter().any(|r| r[kind].trim() == "3")
}
