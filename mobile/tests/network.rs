//! The calls against the core, on the São Paulo sample of the repository.

use peabiru_core as core;
use peabiru_mobile::{
    verify_network, Bearing, CancelToken, Coordinate, ManeuverModifier, ManeuverType, MatchOptions,
    Network, PeabiruError, RoadFeature, Route, RouteEnd, RouteOptions,
};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

const SAMPLE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../r/inst/extdata/spo");

/// A directory of this run of the tests.
fn scratch() -> &'static Path {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(std::process::id().to_string());
        std::fs::create_dir_all(&dir).unwrap();
        dir
    })
}

/// A network of the streets of the sample, saved as `save` does.
fn build(
    name: &str,
    change: impl Fn(&mut core::BuildOptions),
    save: impl Fn(&core::Network, &Path) -> Result<(), core::NetworkError>,
) -> String {
    build_of(&format!("{SAMPLE}/spo_osm.pbf"), name, change, save)
}

fn build_of(
    pbf: &str,
    name: &str,
    change: impl Fn(&mut core::BuildOptions),
    save: impl Fn(&core::Network, &Path) -> Result<(), core::NetworkError>,
) -> String {
    let mut options = core::BuildOptions::default();
    options.car_only = true;
    change(&mut options);
    let network = core::build_network(pbf, &options).unwrap();
    let file = scratch().join(name);
    save(&network, &file).unwrap();
    file.to_str().unwrap().to_string()
}

/// The file of a network with all that the calls need.
fn sample_file() -> &'static str {
    static FILE: OnceLock<String> = OnceLock::new();
    FILE.get_or_init(|| {
        let whole = |o: &mut core::BuildOptions| {
            o.street_names = true;
            o.car_hierarchy = true;
        };
        build("sample.network", whole, |n, f| n.save_mappable(f))
    })
}

fn sample() -> &'static (Network, core::Network) {
    static OPEN: OnceLock<(Network, core::Network)> = OnceLock::new();
    OPEN.get_or_init(|| {
        let network = Network::open(sample_file().into()).unwrap();
        (network, core::Network::open(sample_file()).unwrap())
    })
}

fn at((latitude, longitude): (f64, f64)) -> Coordinate {
    Coordinate {
        latitude,
        longitude,
    }
}

fn token() -> Arc<CancelToken> {
    Arc::new(CancelToken::new())
}

/// The 27 points of the sample, `(lat, lon)`.
fn points() -> Vec<(f64, f64)> {
    let text = std::fs::read_to_string(Path::new(SAMPLE).join("spo_points.csv")).unwrap();
    let rows = text.lines().skip(1).map(|line| {
        let mut cells = line.split(',').skip(1).map(|x| x.parse().unwrap());
        let (lon, lat) = (cells.next().unwrap(), cells.next().unwrap());
        (lat, lon)
    });
    rows.collect()
}

fn go(from: (f64, f64), to: (f64, f64), bearing: Option<Bearing>) -> Result<Route, PeabiruError> {
    let options = RouteOptions::default();
    sample()
        .0
        .route(at(from), at(to), bearing, options, token())
}

const FAR: (f64, f64) = (-23.9, -46.9);

/// A route has what the core says of the pair, and a line that goes from one
/// maneuver to the next.
fn same(route: &Route, rows: &[core::Maneuver]) {
    assert_eq!(route.maneuvers.len(), rows.len());
    let sum = |f: fn(&core::Maneuver) -> i32| f64::from(rows.iter().map(f).sum::<i32>());
    assert_eq!(route.duration, sum(|m| m.duration));
    assert_eq!(route.distance, sum(|m| m.distance));
    let whole = |x: Option<i32>| x.map(f64::from);
    let metres = |f: fn(&core::Maneuver) -> Option<i32>| whole(rows.iter().map(f).sum());
    assert_eq!(route.toll_distance, metres(|m| m.toll_distance));
    assert_eq!(route.ferry_distance, metres(|m| m.ferry_distance));
    assert_eq!(route.unpaved_distance, metres(|m| m.unpaved_distance));
    let left = route.not_avoided.iter().map(|&f| f.into());
    let mut left: Vec<core::RoadFeature> = left.collect();
    left.sort_by_key(|f| core::RoadFeature::ALL.iter().position(|g| g == f));
    assert_eq!(left, rows[0].not_avoided);
    for (k, (m, r)) in route.maneuvers.iter().zip(rows).enumerate() {
        assert_eq!(m.r#type.word(), r.r#type.name());
        assert_eq!(
            m.modifier.map(|w| w.word()),
            r.modifier.map(|w| w.name().to_string())
        );
        assert_eq!(m.exit, r.exit);
        assert_eq!((&m.name, &m.r#ref), (&r.name, &r.r#ref));
        assert_eq!(
            (&m.destination, &m.destination_ref, &m.junction_ref),
            (&r.destination, &r.destination_ref, &r.junction_ref)
        );
        assert_eq!(m.distance, f64::from(r.distance));
        assert_eq!(m.duration, f64::from(r.duration));
        assert_eq!(m.toll_distance, whole(r.toll_distance));
        assert_eq!(m.ferry_distance, whole(r.ferry_distance));
        assert_eq!(m.unpaved_distance, whole(r.unpaved_distance));
        assert_eq!(m.bearing_before, whole(r.bearing_before));
        assert_eq!(m.bearing_after, whole(r.bearing_after));
        assert_eq!(m.place, at((r.lat, r.lon)));
        // the part of the line to the next maneuver is the core's
        let next = route.maneuvers.get(k + 1).unwrap_or(m).line_index as usize;
        let part = &route.line[m.line_index as usize..=next];
        let mut line: Vec<Coordinate> = r.geometry.iter().map(|p| at((p[1], p[0]))).collect();
        line.dedup();
        assert_eq!(part, line);
    }
    let last = route.maneuvers.last().unwrap().line_index as usize;
    assert_eq!(last + 1, route.line.len());
}

#[test]
fn routes_are_the_directions_of_the_core() {
    let points = points();
    let (mut routes, mut turned) = (0, 0);
    let mut p = core::DrivingParams::default();
    for (i, &from) in points.iter().enumerate() {
        for (j, &to) in points.iter().enumerate() {
            // none, and one of the eight winds
            for bearing in [None, Some(f64::from(((i + j) % 8) as i32) * 45.0)] {
                p.bearings = vec![bearing.map(core::Bearing::new)];
                let ours = bearing.map(|degrees| Bearing {
                    degrees,
                    tolerance: 90.0,
                    accuracy: 10.0,
                });
                // the search of the core, not the hierarchy
                let rows = core::driving_directions(&sample().1, &[from], &[to], &p).unwrap();
                match go(from, to, ours) {
                    Ok(route) => {
                        same(&route, &rows[0]);
                        routes += 1;
                        turned +=
                            i32::from(ours.is_some() && Ok(&route) != go(from, to, None).as_ref());
                    }
                    Err(e) => {
                        assert!(matches!(e, PeabiruError::NoRoute { .. }), "{e}");
                        assert!(rows[0].is_empty());
                    }
                }
            }
        }
    }
    assert!(
        routes > 1000 && turned > 100,
        "{routes} routes, {turned} others with a bearing"
    );
    // from a point to itself nothing is driven, however far its street is
    for &p in &points {
        let route = go(p, p, None).unwrap();
        assert_eq!((route.duration, route.distance), (0.0, 0.0));
    }
}

/// Two towns with a toll bridge, a ferry and gravel between them
/// (`tools/river_sample.py`).
#[test]
fn routes_keep_off_what_they_are_asked_to() {
    let data = concat!(env!("CARGO_MANIFEST_DIR"), "/../js/tests/data");
    let marked = |o: &mut core::BuildOptions| {
        o.street_names = true;
        o.car_hierarchy = true;
        o.road_features = true;
    };
    let pbf = format!("{data}/river_osm.pbf");
    let file = build_of(&pbf, "river.network", marked, |n, f| n.save_mappable(f));
    let (ours, theirs) = (
        Network::open(file.clone()).unwrap(),
        core::Network::open(&file).unwrap(),
    );
    assert!(ours.has_road_features() && !sample().0.has_road_features());
    let text = std::fs::read_to_string(format!("{data}/river_points.csv")).unwrap();
    let places = text.lines().skip(1).map(|line| {
        let mut cells = line.split(',').skip(1).map(|x| x.parse::<f64>().unwrap());
        let (lon, lat) = (cells.next().unwrap(), cells.next().unwrap());
        (lat, lon)
    });
    let places: Vec<(f64, f64)> = places.collect();
    let all = [RoadFeature::Toll, RoadFeature::Ferry, RoadFeature::Unpaved];
    let (mut routes, mut left) = (HashSet::new(), HashSet::new());
    for ban in 0..8 {
        let chosen = all.iter().enumerate().filter(|(i, _)| ban >> i & 1 == 1);
        let avoid: HashSet<RoadFeature> = chosen.map(|(_, &f)| f).collect();
        let mut p = core::DrivingParams::default();
        p.avoid = avoid.iter().map(|&f| f.into()).collect();
        for &from in &places {
            for &to in &places {
                let rows = core::driving_directions(&theirs, &[from], &[to], &p).unwrap();
                let options = RouteOptions {
                    avoid: avoid.clone(),
                    ..RouteOptions::default()
                };
                let route = ours.route(at(from), at(to), None, options, token());
                let route = route.unwrap();
                same(&route, &rows[0]);
                for (metres, f) in [
                    (route.toll_distance, RoadFeature::Toll),
                    (route.ferry_distance, RoadFeature::Ferry),
                ] {
                    // no point of the sample is on either
                    let kept = avoid.contains(&f) && !route.not_avoided.contains(&f);
                    assert!(!kept || metres == Some(0.0));
                }
                left.extend(route.not_avoided.iter().copied());
                routes.insert((route.duration as i32, route.distance as i32));
            }
        }
    }
    assert!(routes.len() > 30, "{}", routes.len());
    assert!(left.contains(&RoadFeature::Ferry), "{left:?}");

    let avoid = RouteOptions {
        avoid: HashSet::from([RoadFeature::Toll]),
        ..RouteOptions::default()
    };
    let p = points();
    let e = sample()
        .0
        .route(at(p[21]), at(p[15]), None, avoid, token())
        .unwrap_err();
    assert!(matches!(e, PeabiruError::NoRoadFeatures { .. }), "{e:?}");
    assert!(e.to_string().contains("--road-features"), "{e}");
    let route = go(p[21], p[15], None).unwrap();
    assert!(route.toll_distance.is_none() && route.not_avoided.is_empty());
}

#[test]
fn a_tolerance_and_an_accuracy_reach_the_core() {
    let points = points();
    let mut p = core::DrivingParams::default();
    for (tolerance, accuracy) in [(10.0, 10.0), (90.0, 200.0)] {
        let bearing = Bearing {
            degrees: 200.0,
            tolerance,
            accuracy,
        };
        let mut theirs = core::Bearing::new(200.0);
        (theirs.tolerance, theirs.accuracy) = (tolerance, accuracy);
        p.bearings = vec![Some(theirs)];
        for &from in &points {
            let rows = core::driving_directions(&sample().1, &[from], &[points[4]], &p).unwrap();
            if let Ok(route) = go(from, points[4], Some(bearing)) {
                same(&route, &rows[0]);
            }
        }
    }
}

#[test]
fn a_route_says_why_there_is_none() {
    let p = points();
    let end = |r: Result<Route, PeabiruError>| match r {
        Err(PeabiruError::NoStreetNear { end, .. }) => end,
        other => panic!("{other:?}"),
    };
    assert_eq!(end(go(FAR, p[0], None)), RouteEnd::Origin);
    assert_eq!(end(go(p[0], FAR, None)), RouteEnd::Destination);
    let short = RouteOptions {
        maximum_minutes: 1,
        ..RouteOptions::default()
    };
    let cut = sample().0.route(at(p[21]), at(p[15]), None, short, token());
    assert!(matches!(cut, Err(PeabiruError::NoRoute { .. })), "{cut:?}");
}

/// The limit is of the duration of the route, and not of the way to the
/// streets.
#[test]
fn the_longest_route_is_of_the_time_driven() {
    let points = points();
    let (mut kept, mut elsewhere) = (0, 0);
    for &from in &points {
        for &to in &points {
            let route = go(from, to, None).unwrap();
            let within = |maximum_minutes: u32| {
                let options = RouteOptions {
                    maximum_minutes,
                    ..RouteOptions::default()
                };
                sample().0.route(at(from), at(to), None, options, token())
            };
            let minutes = (route.duration / 60.0).ceil().max(1.0) as u32;
            assert_eq!(within(minutes).as_ref(), Ok(&route));
            kept += 1;
            if minutes == 1 {
                continue;
            }
            match within(minutes - 1) {
                Err(e) => assert!(matches!(e, PeabiruError::NoRoute { .. }), "{e}"),
                // to another street than the one-way street of the destination
                Ok(other) => {
                    assert!(other.duration <= f64::from(minutes - 1) * 60.0);
                    assert_ne!(other.line.last(), route.line.last());
                    elsewhere += 1;
                }
            }
        }
    }
    assert!(kept > 700 && elsewhere > 0, "{kept} {elsewhere}");
}

#[test]
fn snaps_are_those_of_the_core() {
    let mut p = core::SnapParams::default();
    for (i, &(lat, lon)) in points().iter().enumerate() {
        for degrees in [None, Some(i as f64 * 13.0)] {
            p.bearing = degrees.map(core::Bearing::new);
            let theirs = core::snap_to_street(&sample().1, lat, lon, &p)
                .unwrap()
                .unwrap();
            let ours = degrees.map(|degrees| Bearing {
                degrees,
                tolerance: 90.0,
                accuracy: 10.0,
            });
            let ours = sample().0.snap(at((lat, lon)), ours).unwrap().unwrap();
            assert_eq!(ours.place, at((theirs.lat, theirs.lon)));
            assert_eq!(ours.distance, theirs.distance_m);
            assert_eq!((ours.name, ours.r#ref), (theirs.name, theirs.r#ref));
            assert_eq!(ours.bearing, theirs.bearing);
            assert_eq!(ours.bearing_agrees, theirs.bearing_agrees);
            assert_eq!(ours.osm_id, theirs.osm_id);
        }
    }
    assert_eq!(sample().0.snap(at(FAR), None), Ok(None));
}

/// The traces of the packages' tests: along streets, with a gap, and far
/// from any.
fn traces() -> Vec<core::Trace> {
    let file = concat!(env!("CARGO_MANIFEST_DIR"), "/../js/tests/data/spo_ride.gpx");
    core::read_traces(file).unwrap()
}

#[test]
fn traces_are_matched_as_the_core_matches_them() {
    let mut p = core::MatchParams::default();
    let (mut gaps, mut told) = (0, 0);
    for trace in traces() {
        let points: Vec<Coordinate> = trace.points.iter().map(|&q| at(q)).collect();
        for maneuvers in [false, true] {
            p.directions = maneuvers;
            let theirs = core::match_trace(&sample().1, std::slice::from_ref(&trace), &p).unwrap();
            let options = MatchOptions {
                maneuvers,
                ..MatchOptions::default()
            };
            let ours = sample()
                .0
                .match_trace(points.clone(), options, token())
                .unwrap();
            assert_eq!(ours.points.len(), points.len());
            for (a, b) in ours.points.iter().zip(&theirs[0].points) {
                assert_eq!(a.stretch + 1, b.stretch);
                let place = b.matched_lon.map(|lon| at((b.matched_lat.unwrap(), lon)));
                assert_eq!(
                    (a.place, a.distance, a.osm_id),
                    (place, b.distance, b.osm_id)
                );
            }
            assert_eq!(ours.stretches.len(), theirs[0].stretches.len());
            for (a, b) in ours.stretches.iter().zip(&theirs[0].stretches) {
                assert_eq!(a.matched, b.matched);
                assert_eq!(
                    [a.first_point + 1, a.last_point + 1],
                    [b.first_point, b.last_point]
                );
                assert_eq!(a.distance, f64::from(b.distance));
                assert_eq!(a.duration, b.duration.map(f64::from));
                let line: Vec<Coordinate> = b.geometry.iter().map(|q| at((q[1], q[0]))).collect();
                assert_eq!(a.line, line);
                gaps += i32::from(!a.matched);
                assert_eq!(a.maneuvers.is_empty(), !(maneuvers && a.matched));
                if !a.maneuvers.is_empty() {
                    let route = Route {
                        duration: a.duration.unwrap(),
                        distance: a.distance,
                        toll_distance: None,
                        ferry_distance: None,
                        unpaved_distance: None,
                        not_avoided: HashSet::new(),
                        line,
                        maneuvers: a.maneuvers.clone(),
                    };
                    same(&route, &b.maneuvers);
                    told += 1;
                }
            }
        }
    }
    assert!(gaps > 0 && told > 0);
    let none = sample()
        .0
        .match_trace(Vec::new(), MatchOptions::default(), token())
        .unwrap();
    assert!(none.stretches.is_empty() && none.points.is_empty());
}

#[test]
fn input_out_of_range_is_refused() {
    let p = points();
    let network = &sample().0;
    let invalid = |e: PeabiruError, says: &str| {
        assert!(matches!(e, PeabiruError::InvalidInput { .. }), "{e:?}");
        assert!(e.to_string().contains(says), "{e}");
    };
    for (degrees, tolerance, accuracy, says) in [
        (-1.0, 90.0, 10.0, "degrees must be from 0 to 360"),
        (f64::NAN, 90.0, 10.0, "degrees"),
        (10.0, 181.0, 10.0, "tolerance"),
        (10.0, 90.0, 0.0, "accuracy"),
    ] {
        let bearing = Some(Bearing {
            degrees,
            tolerance,
            accuracy,
        });
        invalid(go(p[0], p[1], bearing).unwrap_err(), says);
        invalid(network.snap(at(p[0]), bearing).unwrap_err(), says);
    }
    invalid(go((91.0, 0.0), p[1], None).unwrap_err(), "the origin");
    invalid(
        go(p[0], (0.0, f64::NAN), None).unwrap_err(),
        "the destination",
    );
    invalid(
        network.snap(at((0.0, 181.0)), None).unwrap_err(),
        "the point",
    );
    for maximum_minutes in [0, 10_081, u32::MAX] {
        let options = RouteOptions {
            maximum_minutes,
            ..RouteOptions::default()
        };
        let r = network.route(at(p[0]), at(p[1]), None, options, token());
        invalid(r.unwrap_err(), "maximumMinutes");
    }
    let matched = |points: &[(f64, f64)], options| {
        let points = points.iter().map(|&q| at(q)).collect();
        network.match_trace(points, options, token())
    };
    let options = MatchOptions::default();
    invalid(
        matched(&[p[0], (95.0, 0.0)], options).unwrap_err(),
        "point 1",
    );
    let radius = MatchOptions {
        radius: 1001.0,
        ..options
    };
    invalid(matched(&p, radius).unwrap_err(), "radius");
    // the most there may be, and one more
    let still = vec![p[0]; 10_001];
    assert_eq!(matched(&still[1..], options).unwrap().points.len(), 10_000);
    let too_long = |points: &[(f64, f64)], says: &str| match matched(points, options) {
        Err(PeabiruError::TraceTooLong { message }) => {
            assert!(
                message.contains(says) && message.contains("cut"),
                "{message}"
            );
        }
        other => panic!("{other:?}"),
    };
    too_long(&still, "10001 points");
    // a degree of latitude is 111 km
    let there_and_back = |times: usize| [p[0], (p[0].0 - 1.0, p[0].1)].repeat(times);
    assert!(matched(&there_and_back(22), options).is_ok());
    too_long(&there_and_back(24), "5226 km long");
}

#[test]
fn a_network_without_what_a_call_needs_is_told() {
    let p = points();
    let route = |file: &str| {
        let network = Network::open(file.into()).unwrap();
        let route = network.route(at(p[0]), at(p[1]), None, RouteOptions::default(), token());
        (network, route.unwrap_err())
    };
    let names = |o: &mut core::BuildOptions| o.street_names = true;
    let (network, e) = route(&build("names.network", names, |n, f| n.save_mappable(f)));
    assert!(matches!(e, PeabiruError::NoCarHierarchy { .. }), "{e:?}");
    assert!(e.to_string().contains("--car-hierarchy"), "{e}");
    assert!(network.has_street_names() && !network.has_car_hierarchy());
    // not even where the core would do without
    let trace = vec![at(p[0]), at(p[1])];
    let e = network.match_trace(trace.clone(), MatchOptions::default(), token());
    assert!(
        matches!(e, Err(PeabiruError::NoCarHierarchy { .. })),
        "{e:?}"
    );
    assert!(network.snap(at(p[0]), None).unwrap().is_some());

    let hierarchy = |o: &mut core::BuildOptions| o.car_hierarchy = true;
    let (network, e) = route(&build("plain.network", hierarchy, |n, f| {
        n.save_mappable(f)
    }));
    assert!(matches!(e, PeabiruError::NoStreetNames { .. }), "{e:?}");
    let options = MatchOptions::default();
    assert!(network.match_trace(trace.clone(), options, token()).is_ok());
    let options = MatchOptions {
        maneuvers: true,
        ..options
    };
    let e = network.match_trace(trace, options, token());
    assert!(
        matches!(e, Err(PeabiruError::NoStreetNames { .. })),
        "{e:?}"
    );
}

#[test]
fn a_file_that_cannot_be_used_is_refused() {
    let unusable = |file: &str| match Network::open(file.into()).map(|_| ()) {
        Err(PeabiruError::UnusableFile { message }) => message,
        other => panic!("{other:?}"),
    };
    let there_is_none = scratch().join("none.network");
    let there_is_none = there_is_none.to_str().unwrap();
    assert!(unusable(there_is_none).contains("none.network"));
    unusable(scratch().to_str().unwrap());
    unusable(&format!("{SAMPLE}/spo_osm.pbf"));
    // read whole into memory by the core
    let whole = build("whole.network", |_| (), |n, f| n.save(f));
    assert!(unusable(&whole).contains("--mappable"));
    let bytes = std::fs::read(sample_file()).unwrap();
    for keep in [0, 40, bytes.len() / 2] {
        let short = scratch().join("short.network");
        std::fs::write(&short, &bytes[..keep]).unwrap();
        unusable(short.to_str().unwrap());
    }
    let missing = verify_network(there_is_none.into(), token());
    assert!(matches!(missing, Err(PeabiruError::UnusableFile { .. })));
}

#[test]
fn a_damaged_file_is_found_and_its_panics_are_errors() {
    assert_eq!(verify_network(sample_file().into(), token()), Ok(()));
    let p = points();
    let bytes = std::fs::read(sample_file()).unwrap();
    let mut failed = 0;
    // a stretch of the file at a time is written over
    let parts = 40;
    for part in 0..parts {
        let mut damaged = bytes.clone();
        let from = 4096 + (bytes.len() - 8192) / parts * part;
        damaged[from..from + 2048].fill(0x7f);
        let file = scratch().join(format!("damaged-{part}.network"));
        std::fs::write(&file, damaged).unwrap();
        let file = file.to_str().unwrap().to_string();
        let found = verify_network(file.clone(), token());
        let known = matches!(
            found,
            Err(PeabiruError::DamagedFile { .. } | PeabiruError::UnusableFile { .. })
        );
        assert!(known, "part {part}: {found:?}");
        // whatever the calls say, they return
        let Ok(network) = Network::open(file) else {
            continue;
        };
        for w in p.windows(2) {
            let options = RouteOptions::default();
            let route = network.route(at(w[0]), at(w[1]), None, options, token());
            failed += i32::from(matches!(route, Err(PeabiruError::InternalFailure { .. })));
        }
    }
    assert!(failed > 0);
}

#[test]
fn a_cancelled_call_says_so() {
    let p = points();
    let cancelled = token();
    cancelled.cancel();
    assert!(cancelled.is_cancelled());
    let is = |e: Result<(), PeabiruError>| {
        assert!(matches!(e, Err(PeabiruError::Cancelled { .. })), "{e:?}");
    };
    let network = &sample().0;
    let c = || Arc::clone(&cancelled);
    let route = network.route(at(p[0]), at(p[1]), None, RouteOptions::default(), c());
    is(route.map(|_| ()));
    let trace: Vec<Coordinate> = p.iter().map(|&q| at(q)).collect();
    let options = MatchOptions::default();
    is(network.match_trace(trace, options, c()).map(|_| ()));
    is(network.match_trace(Vec::new(), options, c()).map(|_| ()));
    is(verify_network(sample_file().into(), c()));

    // in the middle of a long one
    let long: Vec<Coordinate> = p.iter().cycle().take(8_000).map(|&q| at(q)).collect();
    let started = std::time::Instant::now();
    let whole = network.match_trace(long.clone(), options, token());
    let whole = whole.map(|_| started.elapsed()).unwrap();
    let stop = token();
    let stopped = std::thread::scope(|scope| {
        let call = scope.spawn(|| network.match_trace(long, options, Arc::clone(&stop)));
        std::thread::sleep(whole / 10);
        let asked = std::time::Instant::now();
        stop.cancel();
        is(call.join().unwrap().map(|_| ()));
        asked.elapsed()
    });
    assert!(stopped < whole / 2, "{stopped:?} of {whole:?}");
}

#[test]
fn the_network_of_the_sample_app_is_one_this_version_reads() {
    // else run make-networks.sh again
    let file = "/ios-example/PeabiruExample/sao-paulo.network";
    let file = format!("{}{file}", env!("CARGO_MANIFEST_DIR"));
    assert_eq!(verify_network(file.clone(), token()), Ok(()));
    let network = Network::open(file).unwrap();
    assert!(network.has_car_hierarchy() && network.has_street_names());
}

#[test]
fn many_threads_use_one_network() {
    let p = points();
    let alone: Vec<_> = p.iter().map(|&to| go(p[0], to, None)).collect();
    std::thread::scope(|scope| {
        for _ in 0..8 {
            scope.spawn(|| {
                for (&to, route) in p.iter().zip(&alone) {
                    assert_eq!(&go(p[0], to, None), route);
                }
            });
        }
    });
}

#[test]
fn what_the_network_holds() {
    let network = &sample().0;
    assert!(network.has_car_hierarchy() && network.has_street_names());
    let b = network.bounds().unwrap();
    assert_eq!(
        [b.west, b.south, b.east, b.north],
        sample().1.street().bbox()
    );
    let inside =
        |q: &(f64, f64)| (b.south..=b.north).contains(&q.0) && (b.west..=b.east).contains(&q.1);
    assert!(points().iter().filter(|q| inside(q)).count() > 20);
    // the words are the core's
    assert_eq!(ManeuverType::EndOfRoad.word(), "end of road");
    assert_eq!(ManeuverType::Other.word(), "other");
    assert_eq!(ManeuverModifier::SharpLeft.word(), "sharp left");
    for &t in core::ManeuverType::ALL {
        assert_eq!(ManeuverType::from(t).word(), t.name());
    }
    for &m in core::ManeuverModifier::ALL {
        assert_eq!(ManeuverModifier::from(m).word(), m.name());
    }
}
