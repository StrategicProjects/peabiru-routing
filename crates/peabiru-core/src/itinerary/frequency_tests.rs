//! `detailed_itineraries()` on networks with frequency-based trips: a
//! synthetic feed on the streets of the São Paulo sample whose answers are
//! worked out by hand (expected waits, the ends of a period, scheduled
//! departures with `exact_times = 1`, transfers between scheduled and
//! frequency-based trips), the same feed with its `exact_times = 1` route
//! written as scheduled trips, and the sample's own feed against
//! `trip_options()` and against the same network with no wait and with a
//! full headway of wait. With `PEABIRU_POA=<dir>`, a route of the Porto
//! Alegre feeds (scheduled) rewritten as `exact_times = 1` frequencies.

use super::{detailed_itineraries_noted, Itinerary, ItineraryLeg, ItineraryParams};
use crate::gtfs::zip::tests::make_zip;
use crate::options::{Criterion, TripOptionsParams};
use crate::transit::layer::FrequencyEntry;
use crate::transit::matrix::TransitData;
use crate::{BuildOptions, RouteError, StreetNetwork, TransitLayer, TransitMode};

/// Four points of the sample 1.2 to 1.9 km from each other in a straight
/// line (20 minutes or more on foot), `(lat, lon)`: A, B, C, D.
const STOPS: [(&str, f64, f64); 4] = [
    ("A", -23.5434789831372, -46.6408289919367),
    ("B", -23.5563116047391, -46.6289648086194),
    ("C", -23.5557456735618, -46.6411907432457),
    ("D", -23.5440447656807, -46.6286032842445),
];

fn clock(s: i32) -> String {
    format!("{:02}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60)
}

/// The synthetic feed. Route F: A to B in 2 minutes, every 10 minutes from
/// 10:00 to 11:00 (`exact_times = 0`). Route X: C to D in 3 minutes, at
/// 10:00, 10:15, 10:30 and 10:45 (`exact_times = 1`, 10:00 to 11:00 every
/// 15 minutes; as four scheduled trips with `x_scheduled`). Route S,
/// scheduled: D to A in 2 minutes at 09:50, 10:05 and 10:20. Route T,
/// scheduled: B to C in 3 minutes every 7 minutes from 10:00 to 11:24.
fn feed(points: &[(f64, f64); 4], x_scheduled: bool) -> Vec<u8> {
    let mut stops = String::from("stop_id,stop_name,stop_lat,stop_lon\n");
    for (k, (name, _, _)) in STOPS.iter().enumerate() {
        stops.push_str(&format!("{name},{name},{},{}\n", points[k].0, points[k].1));
    }
    let mut trips = String::from("route_id,service_id,trip_id\nF,W,f\n");
    let mut times = String::from("trip_id,arrival_time,departure_time,stop_id,stop_sequence\n");
    let mut trip = |id: &str, from: &str, to: &str, dep: i32, ride: i32| {
        times.push_str(&format!("{id},{0},{0},{from},1\n", clock(dep)));
        times.push_str(&format!("{id},{0},{0},{to},2\n", clock(dep + ride)));
    };
    trip("f", "A", "B", 0, 120);
    if x_scheduled {
        for k in 0..4 {
            trips.push_str(&format!("X,W,x{k}\n"));
            trip(&format!("x{k}"), "C", "D", 36_000 + 900 * k, 180);
        }
    } else {
        trips.push_str("X,W,x\n");
        trip("x", "C", "D", 0, 180);
    }
    for (k, dep) in [35_400, 36_300, 37_200].into_iter().enumerate() {
        trips.push_str(&format!("S,W,s{k}\n"));
        trip(&format!("s{k}"), "D", "A", dep, 120);
    }
    for k in 0..13 {
        trips.push_str(&format!("T,W,t{k}\n"));
        trip(&format!("t{k}"), "B", "C", 36_000 + 420 * k, 180);
    }
    let mut frequencies = String::from(
        "trip_id,start_time,end_time,headway_secs,exact_times\nf,10:00:00,11:00:00,600,0\n",
    );
    if !x_scheduled {
        frequencies.push_str("x,10:00:00,11:00:00,900,1\n");
    }
    let routes = "route_id,agency_id,route_short_name,route_long_name,route_type\n\
                  F,1,F,F,3\nX,1,X,X,3\nS,1,S,S,3\nT,1,T,T,3\n";
    make_zip(
        &[
            (
                "agency.txt",
                b"agency_id,agency_name,agency_url,agency_timezone\n1,Test,http://example.org,America/Sao_Paulo\n",
            ),
            (
                "calendar.txt",
                b"service_id,monday,tuesday,wednesday,thursday,friday,saturday,sunday,start_date,end_date\nW,1,1,1,1,1,1,1,20190101,20191231\n",
            ),
            ("routes.txt", routes.as_bytes()),
            ("stops.txt", stops.as_bytes()),
            ("trips.txt", trips.as_bytes()),
            ("stop_times.txt", times.as_bytes()),
            ("frequencies.txt", frequencies.as_bytes()),
        ],
        true,
    )
}

struct Net {
    street: StreetNetwork,
    layer: TransitLayer,
    data: TransitData,
}

impl Net {
    fn new((street, layer): (StreetNetwork, TransitLayer)) -> Net {
        let data = TransitData::new(&street, &layer);
        Net {
            street,
            layer,
            data,
        }
    }

    fn run(
        &self,
        o: &[(f64, f64)],
        d: &[(f64, f64)],
        p: &ItineraryParams,
    ) -> Result<Vec<Vec<Itinerary>>, RouteError> {
        let transit = Some((&self.layer, &self.data));
        let (its, notes) = detailed_itineraries_noted(&self.street, transit, o, d, p)?;
        assert_eq!(notes.expected_waits, !p.transit_modes.is_empty());
        assert_eq!(notes.expected_wait_note().is_some(), notes.expected_waits);
        assert!(notes.warnings(o.len()).is_empty());
        Ok(its)
    }

    /// The itineraries of one pair.
    fn pair(&self, o: (f64, f64), d: (f64, f64), p: &ItineraryParams) -> Vec<Itinerary> {
        self.run(&[o], &[d], p).expect("itineraries").remove(0)
    }
}

/// Parameters by public transport on 2019-05-13 from `departure`, one
/// departure minute.
fn params(departure: i32) -> ItineraryParams {
    ItineraryParams {
        transit_modes: TransitMode::ALL.to_vec(),
        date: 20190513,
        departure_time: departure,
        time_window: 1,
        n_threads: 1,
        ..ItineraryParams::default()
    }
}

fn synthetic(x_scheduled: bool) -> Option<(Net, [(f64, f64); 4])> {
    let spo = crate::sample_data::spo()?;
    let pbf = std::fs::read(format!("{spo}/spo_osm.pbf")).unwrap();
    let pts = [0, 1, 2, 3].map(|k| (STOPS[k].1, STOPS[k].2));
    let zip = feed(&pts, x_scheduled);
    let built =
        crate::transit::build_from_bytes(&pbf, &[("test.zip", &zip)], &BuildOptions::default())
            .expect("the synthetic network");
    assert!(built.1.has_frequencies);
    Some((Net::new(built), pts))
}

fn rides(it: &Itinerary) -> Vec<&ItineraryLeg> {
    it.legs.iter().filter(|l| l.pattern.is_some()).collect()
}

/// The legs add up, and the street legs are not expected waits.
fn check_sums(it: &Itinerary) {
    let total: i32 = it.legs.iter().map(|l| l.duration_s + l.wait_s).sum();
    assert_eq!(total, it.total_duration_s);
    for l in &it.legs {
        if l.pattern.is_none() {
            assert!(!l.expected_wait && l.wait_s == 0);
        }
    }
}

/// The seconds of the street legs before the first ride and after the last.
fn ends(it: &Itinerary) -> (i32, i32) {
    let first = it.legs.iter().position(|l| l.pattern.is_some()).unwrap();
    let last = it.legs.iter().rposition(|l| l.pattern.is_some()).unwrap();
    (
        it.legs[..first].iter().map(|l| l.duration_s).sum(),
        it.legs[last + 1..].iter().map(|l| l.duration_s).sum(),
    )
}

#[test]
fn expected_wait_by_hand() {
    let Some((net, [a, b, _, _])) = synthetic(false) else {
        return;
    };
    // leaving at 10:10: at the stop after the access leg, on board a minute
    // (the least time to board) and half a headway later, 2 minutes' ride
    let its = net.pair(a, b, &params(36_600));
    assert_eq!(its.len(), 1);
    let it = &its[0];
    check_sums(it);
    let r = rides(it);
    assert_eq!(r.len(), 1);
    assert_eq!((r[0].route.as_str(), r[0].mode.as_str()), ("F", "BUS"));
    assert_eq!((r[0].wait_s, r[0].duration_s), (60 + 300, 120));
    assert!(r[0].expected_wait);
    assert_eq!(r[0].trip_id, "f");
    assert_eq!(
        (r[0].board_stop_id.as_str(), r[0].alight_stop_id.as_str()),
        ("test:A", "test:B")
    );
    let (access, egress) = ends(it);
    assert!(access < 120 && egress < 120, "{access} {egress}");
    assert_eq!(it.total_duration_s, access + 360 + 120 + egress);
    assert_eq!((it.departure_s, it.option), (36_600, 1));
    assert_eq!(it.departure_time, "10:10:00");
    // the same at every minute within the period: over a window the
    // earliest is returned
    let mut p = params(36_600);
    p.time_window = 10;
    let w = net.pair(a, b, &p);
    assert_eq!(w, its);

    // before the period: half a headway after its start
    let early = &net.pair(a, b, &params(34_800))[0];
    check_sums(early);
    let r = rides(early);
    assert_eq!(r.len(), 1);
    assert_eq!(34_800 + access + r[0].wait_s, 36_000 + 300);
    assert!(r[0].expected_wait);

    // the last second a vehicle is expected within the period: on board at
    // 11:00:00 exactly; a second later there is none, and the trip is on
    // foot (or there is no trip)
    let last = &net.pair(a, b, &params(39_600 - 360 - access))[0];
    assert_eq!(rides(last).len(), 1);
    assert_eq!(last.total_duration_s, it.total_duration_s);
    let after = net.pair(a, b, &params(39_600 - 360 - access + 1));
    assert!(after.iter().all(|it| rides(it).is_empty()), "{after:?}");
    // and after the period
    let after = net.pair(a, b, &params(40_000));
    assert!(after.iter().all(|it| rides(it).is_empty()));
}

#[test]
fn exact_times_are_scheduled_departures() {
    let Some((net, [_, _, c, d])) = synthetic(false) else {
        return;
    };
    let first = &net.pair(c, d, &params(36_300))[0];
    check_sums(first);
    let (access, _) = ends(first);
    // ready (at the stop, a minute passed) a second before 10:15: on it
    let it = &net.pair(c, d, &params(36_900 - 60 - access - 1))[0];
    check_sums(it);
    let r = rides(it);
    assert_eq!(r.len(), 1);
    assert_eq!(
        (r[0].route.as_str(), r[0].wait_s, r[0].duration_s),
        ("X", 61, 180)
    );
    assert!(!r[0].expected_wait);
    assert_eq!(r[0].trip_id, "x");
    // ready at 10:15:00: that vehicle is gone (a scheduled trip is boarded
    // strictly after), the next leaves at 10:30
    let it = &net.pair(c, d, &params(36_900 - 60 - access))[0];
    let r = rides(it);
    assert_eq!((r[0].route.as_str(), r[0].wait_s), ("X", 60 + 900));
    assert!(!r[0].expected_wait);
    // the last departure is 10:45: there is none at 11:00, the end of the
    // period
    let it = &net.pair(c, d, &params(38_700 - 60 - access - 1))[0];
    assert_eq!(rides(it).len(), 1);
    let none = net.pair(c, d, &params(38_700 - 60 - access));
    assert!(none.iter().all(|it| rides(it).is_empty()), "{none:?}");
    // before the period: the first departure, 10:00
    let it = &net.pair(c, d, &params(34_800))[0];
    assert_eq!(34_800 + access + rides(it)[0].wait_s, 36_000);
}

#[test]
fn scheduled_then_frequency_then_scheduled() {
    let Some((net, [_, _, c, d])) = synthetic(false) else {
        return;
    };
    // from D at 10:00: S at 10:05, at A at 10:07; F expected at 10:13 (a
    // minute and half a headway), at B at 10:15; T at 10:21 (the departure
    // of 10:14 is gone), at C at 10:24
    let it = &net.pair(d, c, &params(36_000))[0];
    check_sums(it);
    let r = rides(it);
    let routes: Vec<&str> = r.iter().map(|l| l.route.as_str()).collect();
    assert_eq!(routes, ["S", "F", "T"], "{it:?}");
    let (access, egress) = ends(it);
    assert_eq!(36_000 + access + r[0].wait_s, 36_300);
    assert_eq!((r[1].wait_s, r[1].duration_s), (360, 120));
    assert_eq!(r[2].wait_s, 37_260 - 36_900);
    let flags: Vec<bool> = r.iter().map(|l| l.expected_wait).collect();
    assert_eq!(flags, [false, true, false]);
    let ids: Vec<&str> = r.iter().map(|l| l.trip_id.as_str()).collect();
    assert_eq!(ids, ["s1", "f", "t3"]);
    assert_eq!(it.total_duration_s, 37_440 - 36_000 + egress);
    // the walks between the rides: none, the stops are the same
    assert_eq!(
        it.legs.len(),
        3 + usize::from(access > 0) + usize::from(egress > 0)
    );
    // the limit of rides is honoured: with two, no such trip
    let mut p = params(36_000);
    p.max_rides = 2;
    for it in net.pair(d, c, &p) {
        assert!(rides(&it).len() <= 2);
        assert!(it.total_duration_s > 37_440 - 36_000);
    }
}

/// The itineraries with the trip of each ride of route `route` left out.
fn without_trips(mut its: Vec<Vec<Itinerary>>, route: &str) -> Vec<Vec<Itinerary>> {
    for it in its.iter_mut().flatten() {
        for l in &mut it.legs {
            if l.route == route {
                l.trip_id.clear();
            }
        }
    }
    its
}

#[test]
fn exact_times_route_as_scheduled_trips() {
    let (Some((freq, pts)), Some((sched, _))) = (synthetic(false), synthetic(true)) else {
        return;
    };
    let (mut o, mut d) = (Vec::new(), Vec::new());
    for i in 0..4 {
        for j in 0..4 {
            if i != j {
                o.push(pts[i]);
                d.push(pts[j]);
            }
        }
    }
    let mut n = 0;
    for departure in [35_000, 36_000, 36_420, 36_840, 37_777, 38_640, 39_000] {
        for (window, shortest) in [(1, true), (7, true), (7, false)] {
            let mut p = params(departure);
            p.time_window = window;
            p.shortest_path = shortest;
            p.osm_link_ids = true;
            let a = without_trips(freq.run(&o, &d, &p).unwrap(), "X");
            let b = without_trips(sched.run(&o, &d, &p).unwrap(), "X");
            assert_eq!(
                a, b,
                "from {departure}, window {window}, shortest {shortest}"
            );
            n += a
                .iter()
                .flatten()
                .filter(|it| rides(it).iter().any(|l| l.route == "X"))
                .count();
        }
    }
    assert!(n > 20, "{n} itineraries ride X");
}

#[test]
fn arguments_on_a_frequency_network() {
    let Some((net, [a, b, c, d])) = synthetic(false) else {
        return;
    };
    // suboptimal_minutes is refused
    let mut p = params(36_000);
    p.shortest_path = false;
    p.suboptimal_minutes = 5;
    let e = net.run(&[d], &[c], &p).unwrap_err();
    assert!(
        matches!(&e, RouteError::Invalid(m) if m.starts_with(
            "suboptimal_minutes must be 0 on a network with frequency-based trips, got 5")),
        "{e:?}"
    );
    // the alternatives: the fastest trip of each minute, one per sequence of
    // routes, the street trip first, then by legs and duration
    p.suboptimal_minutes = 0;
    p.time_window = 30;
    p.max_trip_duration = 120;
    let alts = net.pair(d, c, &p);
    assert!(!alts.is_empty());
    let mut keys = Vec::new();
    for (k, it) in alts.iter().enumerate() {
        check_sums(it);
        assert_eq!(it.option, k as u32 + 1);
        let key: Vec<&str> = rides(it).iter().map(|l| l.route.as_str()).collect();
        assert!(!keys.contains(&key), "{key:?} twice");
        keys.push(key);
    }
    let order: Vec<_> = alts
        .iter()
        .map(|it| (!rides(it).is_empty(), it.legs.len(), it.total_duration_s))
        .collect();
    assert!(order.windows(2).all(|w| w[0] <= w[1]), "{order:?}");
    // the fastest of them is the itinerary of shortest_path
    p.shortest_path = true;
    let best = &net.pair(d, c, &p)[0];
    let fastest = alts.iter().map(|it| it.total_duration_s).min().unwrap();
    assert_eq!(best.total_duration_s, fastest);
    // a street itinerary on the same network is planned as on any other
    let s = ItineraryParams {
        departure_time: 36_000,
        ..ItineraryParams::default()
    };
    let its = net.run(&[a], &[b], &s).unwrap();
    assert!(its[0]
        .iter()
        .all(|it| it.legs.iter().all(|l| !l.expected_wait)));
    // fares: the fare columns are filled in, and max_fare is honoured
    let mut fs = crate::fares::setup_fare_structure(&net.layer, 4.0, "MODE").unwrap();
    fs.transfer_time_allowance = 0.0;
    let mut p = params(36_000);
    p.fare_structure = Some(std::sync::Arc::new(fs));
    let it = &net.pair(d, c, &p)[0];
    check_sums(it);
    assert_eq!(rides(it).len(), 3);
    let total = it.total_fare.expect("a fare");
    assert!(total > 0.0);
    assert_eq!(it.legs.last().unwrap().cumulative_fare, Some(total));
    p.max_fare = total - 0.5;
    for it in net.pair(d, c, &p) {
        assert!(it.total_fare.unwrap() <= total - 0.5, "{it:?}");
    }
}

#[test]
fn the_file_has_the_column() {
    let Some((net, [a, b, _, _])) = synthetic(false) else {
        return;
    };
    let its = net.run(&[a], &[b], &params(36_600)).unwrap();
    let dir = std::env::temp_dir().join(format!("peabiru-expected-wait-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let ids = [("o".to_string(), "d".to_string())];
    let mut columns = crate::ItineraryColumns {
        drop_geometry: true,
        expected_wait: true,
        ..Default::default()
    };
    let d = dir.to_str().unwrap();
    crate::write_itineraries_csv_with(d, &ids, &[(a, b)], &its, &columns).unwrap();
    let text = std::fs::read_to_string(dir.join("from_o_to_d.csv")).unwrap();
    let mut lines = text.lines();
    assert!(lines
        .next()
        .unwrap()
        .ends_with(",segment_duration,wait,expected_wait,distance,route"));
    let rows: Vec<&str> = lines.collect();
    assert_eq!(rows.len(), its[0][0].legs.len());
    for (row, leg) in rows.iter().zip(&its[0][0].legs) {
        let want = if leg.pattern.is_some() {
            ",6.0,true,"
        } else {
            ",0.0,false,"
        };
        assert!(row.contains(want), "{row}");
    }
    // without it, the file of before
    columns.expected_wait = false;
    crate::write_itineraries_csv_with(d, &ids, &[(a, b)], &its, &columns).unwrap();
    let text = std::fs::read_to_string(dir.join("from_o_to_d.csv")).unwrap();
    assert!(text
        .lines()
        .next()
        .unwrap()
        .ends_with(",segment_duration,wait,distance,route"));
    assert!(!text.contains("true") && !text.contains("false"));
    std::fs::remove_dir_all(&dir).unwrap();
}

fn read_points(path: &str) -> Vec<(f64, f64)> {
    let text = std::fs::read_to_string(path).expect("points");
    let mut lines = text.lines();
    let head: Vec<&str> = lines.next().expect("header").split(',').collect();
    let col = |n: &str| head.iter().position(|h| *h == n).expect("column");
    let (la, lo) = (col("lat"), col("lon"));
    lines
        .map(|l| {
            let v: Vec<&str> = l.split(',').collect();
            (v[la].parse().unwrap(), v[lo].parse().unwrap())
        })
        .collect()
}

/// `layer` with the headway of every frequency entry changed by `f`.
fn with_headways(layer: &TransitLayer, f: impl Fn(i32) -> i32) -> TransitLayer {
    let mut layer = layer.clone();
    for t in layer.patterns.iter_mut().flat_map(|p| &mut p.trips) {
        for e in &mut t.frequencies {
            e.headway = f(e.headway);
        }
    }
    layer
}

#[test]
fn sao_paulo_against_trip_options_and_bounds() {
    let Some(spo) = crate::sample_data::spo() else {
        return;
    };
    let built = crate::transit::build_from_dir(spo, &BuildOptions::default()).unwrap();
    let net = Net::new(built);
    let pts = read_points(&format!("{spo}/spo_points.csv"));
    let (mut o, mut d) = (Vec::new(), Vec::new());
    for i in 0..pts.len() {
        for j in 0..pts.len() {
            if i != j && (i + 2 * j) % 2 == 0 {
                o.push(pts[i]);
                d.push(pts[j]);
            }
        }
    }
    assert!(o.len() >= 300, "{} pairs", o.len());
    let mut p = params(14 * 3600);
    p.time_window = 10;
    p.n_threads = 0;
    let its = net.run(&o, &d, &p).unwrap();
    // one thread gives the same
    let mut p1 = p.clone();
    p1.n_threads = 1;
    assert_eq!(net.run(&o[..40], &d[..40], &p1).unwrap(), its[..40]);

    // the fastest option of trip_options() on total time
    let tp = TripOptionsParams {
        transit_modes: p.transit_modes.clone(),
        date: p.date,
        departure_time: p.departure_time,
        time_window: p.time_window,
        criteria: vec![Criterion::Time],
        ..TripOptionsParams::default()
    };
    let transit = Some((&net.layer, &net.data));
    let options = super::trip_options_impl(&net.street, transit, &o, &d, &tp).unwrap();
    let (mut with_rides, mut expected) = (0, 0);
    for (k, (its, opts)) in its.iter().zip(&options).enumerate() {
        assert_eq!(its.len(), usize::from(!opts.is_empty()), "pair {k}");
        let (Some(it), Some(best)) = (its.first(), opts.first()) else {
            continue;
        };
        check_sums(it);
        assert_eq!(it.total_duration_s, best.total_time_s, "pair {k}");
        assert_eq!(it.departure_s, best.departure_s, "pair {k}");
        assert_eq!(Some(it), best.itinerary.as_ref(), "pair {k}");
        let fastest = opts.iter().map(|x| x.total_time_s).min().unwrap();
        assert_eq!(it.total_duration_s, fastest, "pair {k}");
        let r = rides(it);
        with_rides += usize::from(!r.is_empty());
        for l in r {
            // every route of the sample runs by frequency, with no
            // exact_times: a minute and half a headway, at least
            assert!(l.expected_wait && !l.trip_id.is_empty(), "pair {k}");
            assert!(l.wait_s >= 60 + 30, "pair {k}: {l:?}");
            expected += 1;
        }
    }
    assert!(
        with_rides > 100 && expected >= with_rides,
        "{with_rides} {expected}"
    );

    // no wait but the minute to board, and a full headway of wait: the
    // itinerary is never faster than the first nor slower than the second
    let none = Net::new((net.street.clone(), with_headways(&net.layer, |_| 1)));
    let full = Net::new((net.street.clone(), with_headways(&net.layer, |h| 2 * h)));
    let low = none.run(&o, &d, &p).unwrap();
    let high = full.run(&o, &d, &p).unwrap();
    let (mut below, mut above) = (0, 0);
    for k in 0..o.len() {
        let Some(it) = its[k].first() else {
            assert!(high[k].is_empty(), "pair {k}");
            continue;
        };
        let lo = low[k].first().expect("a trip without waits");
        assert!(lo.total_duration_s <= it.total_duration_s, "pair {k}");
        below += usize::from(lo.total_duration_s < it.total_duration_s);
        if let Some(hi) = high[k].first() {
            assert!(it.total_duration_s <= hi.total_duration_s, "pair {k}");
            above += usize::from(it.total_duration_s < hi.total_duration_s);
        }
    }
    assert!(below > 100 && above > 100, "{below} {above}");

    // the alternatives hold the fastest, and fares work
    let mut q = p.clone();
    q.shortest_path = false;
    let alts = net.run(&o[..60], &d[..60], &q).unwrap();
    // the trip by the street mode alone, as a call without public
    // transport gives it: the first of the alternatives, always, and the
    // itinerary of shortest_path when nothing is faster
    let mut w = p.clone();
    w.transit_modes.clear();
    let street = net.run(&o[..60], &d[..60], &w).unwrap();
    let same = |x: &Itinerary, y: &Itinerary| {
        x.total_duration_s == y.total_duration_s
            && x.total_distance == y.total_distance
            && x.legs.len() == 1
            && y.legs.len() == 1
            && x.legs[0].geometry == y.legs[0].geometry
    };
    let mut walked = 0;
    for (k, a) in alts.iter().enumerate() {
        match street[k].first() {
            Some(st) => {
                assert!(same(&a[0], st), "pair {k}");
                assert_eq!(a[0].departure_time, st.departure_time, "pair {k}");
                assert!(a[1..].iter().all(|it| !rides(it).is_empty()), "pair {k}");
            }
            None => assert!(a.iter().all(|it| !rides(it).is_empty()), "pair {k}"),
        }
        if let Some(best) = its[k].first().filter(|it| rides(it).is_empty()) {
            assert!(same(best, &street[k][0]), "pair {k}");
            walked += 1;
        }
    }
    assert!(walked > 3, "{walked} pairs walk");
    for (k, a) in alts.iter().enumerate() {
        let fastest = a.iter().map(|it| it.total_duration_s).min();
        assert_eq!(
            fastest,
            its[k].first().map(|it| it.total_duration_s),
            "pair {k}"
        );
        a.iter().for_each(check_sums);
    }
    assert!(alts.iter().any(|a| a.len() > 1));
    let fs = crate::fares::setup_fare_structure(&net.layer, 4.4, "MODE").unwrap();
    let mut f = p.clone();
    f.fare_structure = Some(std::sync::Arc::new(fs));
    let fared = net.run(&o[..60], &d[..60], &f).unwrap();
    for (k, v) in fared.iter().enumerate() {
        let (Some(a), Some(b)) = (v.first(), its[k].first()) else {
            assert_eq!(v.len(), its[k].len());
            continue;
        };
        assert_eq!(a.total_duration_s, b.total_duration_s, "pair {k}");
        let n = rides(a).len();
        assert_eq!(a.total_fare.is_some_and(|x| x > 0.0), n > 0, "pair {k}");
    }
}

/// `layer` with the scheduled trips of the patterns of `route` written as
/// frequency-based trips with `exact_times = 1` and the same departures:
/// the trips of a pattern with the same times from their first stop become
/// one template, and each run of its departures a constant headway apart
/// one period.
fn route_as_exact_frequencies(layer: &TransitLayer, route: &str) -> (TransitLayer, usize) {
    let mut layer = layer.clone();
    let mut n = 0;
    for pat in layer.patterns.iter_mut().filter(|p| p.route_id == route) {
        let mut templates: Vec<crate::transit::layer::TripSchedule> = Vec::new();
        let mut starts: Vec<Vec<i32>> = Vec::new();
        for t in &pat.trips {
            assert!(!t.is_frequency());
            let start = t.arrivals[0];
            let mut template = t.clone();
            for v in template.arrivals.iter_mut().chain(&mut template.departures) {
                *v -= start;
            }
            let same = |o: &crate::transit::layer::TripSchedule| {
                o.service == template.service
                    && o.arrivals == template.arrivals
                    && o.departures == template.departures
                    && o.direction_id == template.direction_id
            };
            match templates.iter().position(same) {
                Some(k) => starts[k].push(start),
                None => {
                    templates.push(template);
                    starts.push(vec![start]);
                }
            }
        }
        for (template, starts) in templates.iter_mut().zip(&mut starts) {
            starts.sort_unstable();
            starts.dedup();
            let mut k = 0;
            while k < starts.len() {
                let mut last = k;
                let mut headway = 1;
                if k + 1 < starts.len() {
                    headway = starts[k + 1] - starts[k];
                    last = k + 1;
                    while last + 1 < starts.len() && starts[last + 1] - starts[last] == headway {
                        last += 1;
                    }
                }
                template.frequencies.push(FrequencyEntry {
                    start: starts[k],
                    end: starts[last] + 1,
                    headway,
                    exact: true,
                });
                n += last - k + 1;
                k = last + 1;
            }
        }
        pat.trips = templates.into();
        pat.has_frequencies = true;
        pat.has_schedules = false;
    }
    layer.has_frequencies = true;
    (layer, n)
}

#[test]
fn porto_alegre_route_as_exact_frequencies() {
    let Some(poa) = crate::sample_data::poa() else {
        return;
    };
    let (street, layer) = crate::transit::build_from_dir(&poa, &BuildOptions::default()).unwrap();
    assert!(!layer.has_frequencies);
    // origins and destinations at stops spread over the network
    let pts: Vec<(f64, f64)> = (0..layer.stop_ids.len())
        .step_by((layer.stop_ids.len() / 40).max(1))
        .map(|s| (layer.stop_lat[s], layer.stop_lon[s]))
        .collect();
    let (mut o, mut d) = (Vec::new(), Vec::new());
    for i in 0..pts.len() {
        for j in 0..pts.len() {
            if i != j && (i * 7 + j) % 5 == 0 {
                o.push(pts[i]);
                d.push(pts[j]);
            }
        }
    }
    let data = TransitData::new(&street, &layer);
    let mut p = params(14 * 3600);
    p.time_window = 5;
    p.n_threads = 0;
    // the scheduled network through the same search
    let base = super::expected_wait_itineraries(&street, (&layer, &data), &o, &d, &p).unwrap();
    // the routes most ridden by these pairs
    let mut count: std::collections::BTreeMap<&str, usize> = Default::default();
    for l in base.iter().flatten().flat_map(|it| &it.legs) {
        if l.pattern.is_some() {
            *count.entry(l.route.as_str()).or_default() += 1;
        }
    }
    let mut routes: Vec<(usize, &str)> = count.into_iter().map(|(r, n)| (n, r)).collect();
    routes.sort_unstable_by(|a, b| b.cmp(a));
    assert!(routes.len() >= 4 && routes[3].0 >= 5, "{routes:?}");
    for &(_, route) in routes.iter().take(4) {
        let (changed, n) = route_as_exact_frequencies(&layer, route);
        assert!(n > 10, "route {route}: {n} departures");
        assert!(changed.patterns.iter().any(|p| p.route_id == route
            && p.trips
                .iter()
                .any(|t| t.frequencies.iter().any(|e| e.headway > 1))));
        let cdata = TransitData::new(&street, &changed);
        let (its, notes) =
            detailed_itineraries_noted(&street, Some((&changed, &cdata)), &o, &d, &p).unwrap();
        assert!(notes.expected_waits);
        let on_route = its
            .iter()
            .flatten()
            .filter(|it| it.legs.iter().any(|l| l.route == route))
            .count();
        assert!(its
            .iter()
            .flatten()
            .all(|it| it.legs.iter().all(|l| !l.expected_wait)));
        assert_eq!(
            without_trips(its, route),
            without_trips(base.clone(), route),
            "route {route}"
        );
        eprintln!(
            "route {route}: {n} departures as exact_times frequencies, {} pairs, {on_route} \
             itineraries on it",
            o.len()
        );
    }
}
