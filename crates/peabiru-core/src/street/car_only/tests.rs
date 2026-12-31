//! A network for cars alone gives a car what the whole one gives, and
//! refuses everything else.

// the parameters are set as a caller outside the crate has to set them
#![allow(clippy::field_reassign_with_default)]

use super::*;
use crate::{
    BuildOptions, DrivingParams, ItineraryParams, MatchParams, Mode, Network, RouteParams, Trace,
};

/// The São Paulo sample's streets, whole and for cars alone, and points on
/// them.
type Sample = (Network, Network, Vec<(f64, f64)>);

fn sample(opts: impl Fn(&mut BuildOptions)) -> Option<Sample> {
    let spo = crate::sample_data::spo()?;
    let pbf = format!("{spo}/spo_osm.pbf");
    let mut o = BuildOptions::default();
    o.street_names = true;
    opts(&mut o);
    let whole = crate::build_network(&pbf, &o).unwrap();
    o.car_only = true;
    let car = crate::build_network(&pbf, &o).unwrap();
    let pts = std::fs::read_to_string(format!("{spo}/spo_points.csv")).unwrap();
    let point = |line: &str| {
        let f: Vec<&str> = line.split(',').collect();
        (f[2].parse().unwrap(), f[1].parse().unwrap())
    };
    Some((whole, car, pts.lines().skip(1).map(point).collect()))
}

/// The pair of `whole` that each pair of `car` was, by all that is kept of
/// it: they are in the same order.
fn pairs_of(whole: &StreetNetwork, car: &StreetNetwork) -> Vec<u32> {
    let is = |net: &StreetNetwork, k: usize| {
        let points: Vec<(i32, i32)> = net.pair_points(k).collect();
        let flags = [2 * k, 2 * k + 1].map(|e| net.edge_flags[e] & !RESTRICTION_START);
        let speeds = [2 * k, 2 * k + 1].map(|e| net.edge_speed_cms[e]);
        let names = net
            .names
            .as_ref()
            .map(|n| [n.edge(2 * k).name, n.edge(2 * k).highway]);
        let bearings = (net.pair_in_brad[k], net.pair_out_brad[k]);
        let way = (net.pair_way[k], net.pair_class[k], net.pair_length_mm[k]);
        (
            points,
            flags,
            speeds,
            names.map(|n| n.map(|t| t.map(String::from))),
            bearings,
            way,
        )
    };
    let mut from = 0..whole.pair_from.len();
    (0..car.pair_from.len())
        .map(|k| {
            let this = is(car, k);
            from.find(|&w| is(whole, w) == this)
                .expect("a pair of the whole network") as u32
        })
        .collect()
}

#[test]
fn a_car_goes_as_on_the_whole_network() {
    for hierarchy in [false, true] {
        let Some((whole, car, pts)) = sample(|o| o.car_hierarchy = hierarchy) else {
            return;
        };
        let (a, b) = (whole.street(), car.street());
        assert!(car.is_car_only() && !whole.is_car_only());
        assert!(
            b.n_edges() < a.n_edges() * 3 / 4,
            "{} of {}",
            b.n_edges(),
            a.n_edges()
        );
        assert!(b.n_vertices() < a.n_vertices());
        assert_eq!(b.envelope, a.envelope);
        assert!(b.n_restrictions() <= a.n_restrictions());
        // every pair a car may use is there
        let old = pairs_of(a, b);
        let by_car = |net: &StreetNetwork| {
            let open = |f: &[u32]| (f[0] | f[1]) & ALLOWS_CAR != 0;
            net.edge_flags.chunks_exact(2).filter(|f| open(f)).count()
        };
        assert_eq!(by_car(a), by_car(b));
        let edge = |e: u32| 2 * old[e as usize / 2] + e % 2;

        let (from, to) = (&pts[..pts.len() - 7], &pts[7..]);
        let mut dp = DrivingParams::default();
        dp.n_threads = 1;
        let told = crate::driving_directions(&whole, from, to, &dp).unwrap();
        assert!(told.iter().flatten().count() > 5 * from.len());
        assert_eq!(
            crate::driving_directions(&car, from, to, &dp).unwrap(),
            told
        );

        let mut ip = ItineraryParams::default();
        ip.mode = Mode::Car;
        ip.osm_link_ids = true;
        let trips = crate::detailed_itineraries(&whole, from, to, &ip).unwrap();
        let mut same = crate::detailed_itineraries(&car, from, to, &ip).unwrap();
        for leg in same.iter_mut().flatten().flat_map(|t| &mut t.legs) {
            leg.edge_ids.iter_mut().for_each(|e| *e = edge(*e));
        }
        assert_eq!(same, trips);

        let mut mp = MatchParams::default();
        mp.directions = true;
        let line = |t: &crate::Itinerary| {
            let points = t.legs.iter().flat_map(|l| &l.geometry);
            Trace::new("t", points.map(|p| (p[1], p[0])).collect())
        };
        let traces: Vec<Trace> = trips.iter().flatten().take(12).map(line).collect();
        let drives = crate::match_trace(&whole, &traces, &mp).unwrap();
        let mut same = crate::match_trace(&car, &traces, &mp).unwrap();
        for t in &mut same {
            for s in &mut t.stretches {
                s.edge_ids.iter_mut().for_each(|e| *e = edge(*e));
            }
            for p in &mut t.points {
                p.edge_id = p.edge_id.map(edge);
            }
        }
        assert_eq!(same, drives);

        let p = RouteParams::default();
        let matrix = |net: &Network| {
            crate::street_travel_time_matrix(net, &pts, &pts, Mode::Car, &p).unwrap()
        };
        assert_eq!(matrix(&car), matrix(&whole));
        let surface = |net: &Network| {
            crate::street_travel_time_surface(net, &pts[..3], Mode::Car, &p, &[50], 11).unwrap()
        };
        assert_eq!(
            format!("{:?}", surface(&car)),
            format!("{:?}", surface(&whole))
        );
        let snap = |net: &Network| crate::find_snap(net, &pts, 1600.0, Mode::Car).unwrap();
        assert_eq!(format!("{:?}", snap(&car)), format!("{:?}", snap(&whole)));
        car.verify().unwrap();
    }
}

/// Random turn restrictions, some of them on ways that only a walker or a
/// cyclist may use: a car keeps those that bear on it.
#[test]
fn restrictions_that_bear_on_a_car_are_kept() {
    use crate::street::flags::ALLOWS_PEDESTRIAN;
    use crate::street::link::tests::Rng;
    let (mut trips, mut dropped, mut kept_closed) = (0, 0, 0);
    for seed in 1..40 {
        let mut net = crate::street::p2p::tests::restricted_grid(seed);
        let mut rng = Rng(seed);
        for k in 0..net.pair_from.len() {
            if rng.next() % 5 == 0 {
                for e in [2 * k, 2 * k + 1] {
                    net.edge_flags[e] = net.edge_flags[e] & !ALLOWS_CAR | ALLOWS_PEDESTRIAN;
                }
            }
        }
        let car = keep_what_a_car_needs(net.clone(), 2);
        let closed = |f: &[u32]| (f[0] | f[1]) & ALLOWS_CAR == 0;
        kept_closed += car.edge_flags.chunks_exact(2).filter(|f| closed(f)).count();
        dropped += net.restrictions.len() - car.restrictions.len();
        assert!(car.restrictions.iter().all(|r| {
            car.edge_flags[r.from_edge as usize] & (ALLOWS_CAR | RESTRICTION_START)
                == ALLOWS_CAR | RESTRICTION_START
        }));
        let starts = car
            .edge_flags
            .iter()
            .filter(|f| **f & RESTRICTION_START != 0);
        let mut from: Vec<u32> = car.restrictions.from_edge.to_vec();
        from.sort_unstable();
        from.dedup();
        assert_eq!(starts.count(), from.len());
        let (whole, car) = (
            Network::new(net, Default::default()),
            Network::new(car, Default::default()),
        );
        let pts: Vec<(f64, f64)> = (0..12)
            .map(|_| (0.006 * rng.unit(), 0.006 * rng.unit()))
            .collect();
        let p = RouteParams::default();
        let secs = |net: &Network| {
            crate::street_travel_time_matrix(net, &pts, &pts, Mode::Car, &p).unwrap()
        };
        assert_eq!(secs(&car), secs(&whole), "seed {seed}");
        let mut ip = ItineraryParams::default();
        ip.mode = Mode::Car;
        let (from, to) = (&pts[..11], &pts[1..]);
        let of = |net: &Network| crate::detailed_itineraries(net, from, to, &ip).unwrap();
        let there = of(&whole);
        trips += there.iter().flatten().count();
        assert_eq!(of(&car), there, "seed {seed}");
    }
    assert!(
        trips > 200 && dropped > 40 && kept_closed > 10,
        "{trips} {dropped} {kept_closed}"
    );
}

#[track_caller]
fn says(e: Result<(), crate::RouteError>, what: &str) {
    let e = e.unwrap_err().to_string();
    assert!(e.contains(what) && e.contains("car_only"), "{e}");
}

#[test]
fn other_modes_are_refused_by_name() {
    let Some((_, car, pts)) = sample(|_| ()) else {
        return;
    };
    let pts = &pts[..2];
    let p = RouteParams::default();
    let cell = vec![vec![1.0; 2]];
    let there = crate::Destinations::new(pts, &cell);
    for (mode, name) in [(Mode::Walk, "WALK"), (Mode::Bicycle, "BICYCLE")] {
        let what = format!("no streets for {name}");
        let m = crate::street_travel_time_matrix(&car, pts, pts, mode, &p);
        says(m.map(|_| ()), &what);
        let a = Default::default();
        let a = crate::street_accessibility(&car, pts, &there, mode, &p, &[50], &a);
        says(a.map(|_| ()), &what);
        let s = crate::street_travel_time_surface(&car, pts, mode, &p, &[50], 11);
        says(s.map(|_| ()), &what);
        says(crate::find_snap(&car, pts, 100.0, mode).map(|_| ()), &what);
        let mut ip = ItineraryParams::default();
        ip.mode = mode;
        says(
            crate::detailed_itineraries(&car, pts, pts, &ip).map(|_| ()),
            &what,
        );
        let mut op = crate::TripOptionsParams::default();
        op.mode = mode;
        says(crate::trip_options(&car, pts, pts, &op).map(|_| ()), &what);
        let mut tp = crate::TransitParams::default();
        tp.mode = mode;
        tp.transit_modes = Vec::new();
        says(
            crate::pareto_frontier(&car, pts, pts, &tp, &[1.0]).map(|_| ()),
            &what,
        );
    }
    // a car to the stops, of which there are none
    let what = "no public transport";
    let mut ip = ItineraryParams::default();
    ip.mode = Mode::Car;
    ip.transit_modes = vec![crate::TransitMode::Bus];
    says(
        crate::detailed_itineraries(&car, pts, pts, &ip).map(|_| ()),
        what,
    );
    let mut op = crate::TripOptionsParams::default();
    op.mode = Mode::Car;
    op.transit_modes = ip.transit_modes.clone();
    says(crate::trip_options(&car, pts, pts, &op).map(|_| ()), what);
    let tp = crate::TransitParams::default();
    says(
        crate::transit_travel_time_matrix(&car, pts, pts, &tp).map(|_| ()),
        what,
    );
    // the tables of what is not there are empty, as without any feed
    assert!(crate::transit_routes(&car).unwrap().is_empty());
    let change = [crate::TransitModification::remove_trips(["R"])];
    let e = crate::apply_transit_scenario(&car, &change)
        .unwrap_err()
        .to_string();
    assert!(e.contains("car_only"), "{e}");
}

/// A build for cars with anything but the streets, or without a street for
/// them, is an error.
#[test]
fn what_cannot_be_built() {
    let Some(spo) = crate::sample_data::spo() else {
        return;
    };
    let mut o = BuildOptions::default();
    o.car_only = true;
    let read = |f: &str| std::fs::read(format!("{spo}/{f}")).unwrap();
    let (pbf, gtfs) = (read("spo_osm.pbf"), read("spo_gtfs.zip"));
    let feeds: [(&str, &[u8]); 1] = [("spo_gtfs.zip", &gtfs)];
    let bytes = crate::build_from_bytes(&pbf, &feeds, &o).map(|_| ());
    let dir = crate::build_from_dir(spo, &o).map(|_| ());
    for e in [bytes.unwrap_err(), dir.unwrap_err()] {
        let e = e.to_string();
        assert!(e.contains("spo_gtfs.zip") && e.contains("car_only"), "{e}");
    }
    // the same network from the bytes alone, whatever the slopes
    o.elevation = crate::Elevation::Tobler;
    let net = crate::build_from_bytes(&pbf, &[], &o).unwrap();
    assert!(net.is_car_only() && net.transit().is_none());
    assert_eq!(net.street().elevation(), crate::Elevation::None);
    let alone = crate::build_network(format!("{spo}/spo_osm.pbf"), &o).unwrap();
    assert_eq!(alone.to_bytes(), net.to_bytes());
}
