//! Map matching on streets made by hand and on the São Paulo sample, and the
//! readers of traces.

// the parameters are filled in as the callers of the crate have to
#![allow(clippy::field_reassign_with_default)]

mod files;
mod sample;

use super::*;
use crate::guidance::tests::osrm::Json;
use crate::guidance::tests::{degrees, At, Town};
use crate::matching::osrm::osrm_match;
use crate::OsrmParams;

/// Two streets to the east 100 m apart, `First Street` and `Second Street`,
/// and one between them every 100 m, all both ways.
fn blocks() -> Town {
    let mut town = Town::default();
    let row = |y: f64| -> Vec<At> { (0..=5).map(|k| (100.0 * f64::from(k), y)).collect() };
    town.way("highway=residential|name=First Street", &row(0.0));
    town.way("highway=residential|name=Second Street", &row(100.0));
    for k in 0..=5 {
        let x = 100.0 * f64::from(k);
        let tags = format!("highway=residential|name=Side {k}");
        town.way(&tags, &[(x, 0.0), (x, 100.0)]);
    }
    // the loose end a town needs, away from it all
    town.way(
        "highway=residential|name=Way Out",
        &[(500.0, 0.0), (900.0, 0.0)],
    );
    town
}

fn trace(points: &[At]) -> Trace {
    Trace::new("t", points.iter().map(|&p| degrees(p)).collect())
}

fn matched_with(net: &StreetNetwork, points: &[At], p: &MatchParams) -> MatchedTrace {
    let mut all = match_trace(net, &[trace(points)], p).unwrap();
    assert_eq!(all.len(), 1);
    let out = all.remove(0);
    assert_holds_together(net, &out, points.len());
    out
}

fn matched_to(net: &StreetNetwork, points: &[At]) -> MatchedTrace {
    matched_with(net, points, &MatchParams::default())
}

/// What holds of any matched trace: the points are all there, the stretches
/// follow each other and take turns, the edges are a way a car may drive.
fn assert_holds_together(net: &StreetNetwork, t: &MatchedTrace, n: usize) {
    assert_eq!(t.points.len(), n);
    for (k, m) in t.points.iter().enumerate() {
        assert_eq!(m.point as usize, k + 1);
        let s = &t.stretches[m.stretch as usize - 1];
        assert_eq!(s.stretch, m.stretch);
        assert_eq!(s.matched, m.matched);
        assert!((s.first_point..=s.last_point).contains(&m.point), "{m:?}");
        assert_eq!(m.edge_id.is_some(), m.matched);
        if let Some(e) = m.edge_id {
            assert!(s.edge_ids.contains(&e), "{m:?}");
            let length = f64::from(net.pair_length_mm[e as usize / 2]) / 1000.0;
            assert!((0.0..=length).contains(&m.offset.unwrap()), "{m:?}");
        }
    }
    for w in t.stretches.windows(2) {
        assert_eq!(w[0].stretch + 1, w[1].stretch);
        assert_ne!(w[0].matched, w[1].matched);
        assert_eq!(w[0].last_point, w[1].first_point);
    }
    if let (Some(first), Some(last)) = (t.stretches.first(), t.stretches.last()) {
        assert_eq!((first.first_point, last.last_point as usize), (1, n));
    }
    for s in &t.stretches {
        assert_eq!(s.duration.is_some(), s.matched);
        assert_eq!(s.edge_ids.is_empty(), !s.matched);
        for w in s.edge_ids.windows(2) {
            let [a, b] = [w[0], w[1]].map(|e| e as usize);
            assert_eq!(net.edge_to(a), net.edge_to(b ^ 1), "{:?}", s.edge_ids);
        }
        assert!(s
            .edge_ids
            .iter()
            .all(|&e| places::open_to_cars(net, e as usize)));
    }
}

/// The junctions of the edges of a stretch, metres east and north.
fn way(net: &StreetNetwork, s: &MatchedStretch) -> Vec<(i32, i32)> {
    let metres = |v: usize| {
        let m = |x: i32| (f64::from(x) / 90.0).round() as i32;
        (m(net.v_lon[v]), m(net.v_lat[v]))
    };
    let start = s.edge_ids.first().map(|&e| net.edge_to(e as usize ^ 1));
    let ends = s.edge_ids.iter().map(|&e| net.edge_to(e as usize));
    start.into_iter().chain(ends).map(metres).collect()
}

/// `(matched, first_point, last_point)` of each stretch.
fn parts(t: &MatchedTrace) -> Vec<(bool, u32, u32)> {
    let part = |s: &MatchedStretch| (s.matched, s.first_point, s.last_point);
    t.stretches.iter().map(part).collect()
}

#[test]
fn a_line_along_the_streets_and_its_points() {
    let net = blocks().network(true);
    let line = [(30.0, 0.0), (200.0, 0.0), (200.0, 100.0), (250.0, 100.0)];
    let t = matched_to(&net, &line);
    assert_eq!(parts(&t), [(true, 1, 4)]);
    let s = &t.stretches[0];
    let through = [(0, 0), (100, 0), (200, 0), (200, 100), (300, 100)];
    assert_eq!(way(&net, s), through);
    assert_eq!(s.distance, 320);
    assert_eq!(s.geometry.len(), 5);
    let [lon, lat] = s.geometry[0];
    assert_eq!((lat, lon), degrees(line[0]));
    let at: Vec<_> = t.points.iter().map(|m| m.offset.unwrap()).collect();
    assert!(
        (at[0] - 30.0).abs() < 0.2 && (at[3] - 50.0).abs() < 0.2,
        "{at:?}"
    );
    assert!(t.points.iter().all(|m| m.distance.unwrap() < 0.1));
    assert_eq!(t.points[3].osm_id, Some(2));
    assert!(s.edge_id_list().starts_with('[') && s.maneuvers.is_empty());

    // the way back is on the other edges of the same streets
    let back: Vec<At> = line.iter().rev().copied().collect();
    let b = matched_to(&net, &back);
    let there: Vec<u32> = s.edge_ids.iter().rev().map(|e| e ^ 1).collect();
    assert_eq!(b.stretches[0].edge_ids, there);
}

/// The same way from points up to 12 m off it, forward and back along it,
/// every 5 m or so.
#[test]
fn points_beside_the_street() {
    let net = blocks().network(false);
    let mut rng = crate::street::link::tests::Rng(7);
    let corners = [(30.0, 0.0), (200.0, 0.0), (200.0, 100.0), (450.0, 100.0)];
    for step in [5.0, 25.0, 60.0] {
        let mut points: Vec<At> = Vec::new();
        for w in corners.windows(2) {
            let (dx, dy): At = (w[1].0 - w[0].0, w[1].1 - w[0].1);
            let n = ((dx.abs() + dy.abs()) / step) as i32;
            for k in 0..n {
                let part = f64::from(k) / f64::from(n);
                let mut off = || 24.0 * (rng.unit() - 0.5);
                points.push((w[0].0 + part * dx + off(), w[0].1 + part * dy + off()));
            }
        }
        points.push(corners[3]);
        let t = matched_to(&net, &points);
        assert_eq!(parts(&t), [(true, 1, points.len() as u32)], "{step}");
        let through = [
            (0, 0),
            (100, 0),
            (200, 0),
            (200, 100),
            (300, 100),
            (400, 100),
            (500, 100),
        ];
        assert_eq!(way(&net, &t.stretches[0]), through, "{step}");
    }
}

/// A point a little behind the one before, over a junction: the car does not
/// turn round, nor go round the block.
#[test]
fn a_point_that_slips_back_over_a_junction() {
    let net = blocks().network(false);
    let xs = [150.0, 180.0, 208.0, 186.0, 210.0, 240.0, 290.0];
    let points: Vec<At> = xs.iter().map(|&x| (x, 1.0)).collect();
    let t = matched_to(&net, &points);
    assert_eq!(way(&net, &t.stretches[0]), [(100, 0), (200, 0), (300, 0)]);
    let on: Vec<u32> = t.points.iter().map(|m| m.edge_id.unwrap()).collect();
    let [a, b] = t.stretches[0].edge_ids[..] else {
        panic!("{on:?}")
    };
    assert_eq!(on, [a, a, b, a, b, b, b]);
}

/// A drive is from the place of its first point to that of its last, and the
/// points that noise puts beyond them are held there.
#[test]
fn noise_at_the_ends_of_a_drive() {
    let mut town = blocks();
    town.ways[0].0.push(("oneway".into(), "yes".into()));
    let net = town.network(true);
    let mut p = MatchParams::default();
    p.directions = true;
    let on = |xs: &[f64]| {
        let points: Vec<At> = xs.iter().map(|&x| (x, 0.0)).collect();
        let t = matched_with(&net, &points, &p);
        assert_eq!(parts(&t), [(true, 1, xs.len() as u32)], "{xs:?}");
        let s = &t.stretches[0];
        let metres = |lon: f64| (lon * 1e7 / 90.0).round() as i32;
        let ends = [s.geometry[0], s.geometry[s.geometry.len() - 1]].map(|p| metres(p[0]));
        let at: Vec<i32> = t
            .points
            .iter()
            .map(|m| metres(m.matched_lon.unwrap()))
            .collect();
        // the line, the points and the directions have the same ends
        assert_eq!(ends, [at[0], at[at.len() - 1]], "{xs:?}");
        let told = [&s.maneuvers[0], &s.maneuvers[s.maneuvers.len() - 1]].map(|m| metres(m.lon));
        assert_eq!(told, ends, "{xs:?}");
        assert!(
            (s.distance - (ends[1] - ends[0])).abs() <= 1,
            "{xs:?}: {s:?}"
        );
        for (m, x) in t.points.iter().zip(xs) {
            let off = (x - f64::from(metres(m.matched_lon.unwrap()))).abs();
            assert!((m.distance.unwrap() - off).abs() < 0.6, "{xs:?}: {m:?}");
        }
        at
    };
    // on one edge, by one point and by more; points close together, which do
    // not vote, are held too
    assert_eq!(on(&[140.0, 110.0, 190.0]), [140, 140, 190]);
    assert_eq!(on(&[110.0, 190.0, 160.0]), [110, 160, 160]);
    assert_eq!(
        on(&[150.0, 120.0, 131.0, 165.0, 190.0, 175.0]),
        [150, 150, 150, 165, 175, 175]
    );
    // over junctions
    assert_eq!(
        on(&[130.0, 105.0, 190.0, 290.0, 265.0]),
        [130, 130, 190, 265, 265]
    );
    // the last point behind the first: the car has not moved
    assert_eq!(on(&[140.0, 125.0]), [140, 140]);
    assert_eq!(on(&[140.0, 155.0, 138.0]), [140, 140, 140]);
    // points that go back by more than noise go nowhere on a one-way street
    let t = matched_with(&net, &[(140.0, 0.0), (110.0, 0.0)], &p);
    assert_eq!(parts(&t), [(false, 1, 2)]);
}

/// A car that does turn round, at the end of a street.
#[test]
fn a_car_that_turns_round() {
    let net = blocks().network(false);
    let there = (0..=8).map(|k| (150.0 + 20.0 * f64::from(k), 0.0));
    let back = (0..=8).map(|k| (290.0 - 20.0 * f64::from(k), 0.0));
    let points: Vec<At> = there.chain(back).collect();
    let t = matched_to(&net, &points);
    let through = [(100, 0), (200, 0), (300, 0), (200, 0), (100, 0)];
    assert_eq!(way(&net, &t.stretches[0]), through);
}

#[test]
fn points_far_apart_take_the_fastest_way() {
    let net = blocks().network(false);
    let t = matched_to(&net, &[(50.0, 0.0), (450.0, 0.0)]);
    let through: Vec<(i32, i32)> = (0..=5).map(|k| (100 * k, 0)).collect();
    assert_eq!(way(&net, &t.stretches[0]), through);
}

/// A trace that leaves the streets, comes back to them, and leaves again.
#[test]
fn a_part_on_no_street_is_a_gap() {
    let net = blocks().network(true);
    let points = [
        (-300.0, 300.0),
        (110.0, 100.0),
        (150.0, 100.0),
        (190.0, 100.0),
        (230.0, 180.0),
        (280.0, 220.0),
        (330.0, 170.0),
        (350.0, 100.0),
        (390.0, 100.0),
        (450.0, 300.0),
    ];
    let mut p = MatchParams::default();
    p.directions = true;
    let t = matched_with(&net, &points, &p);
    assert_eq!(
        parts(&t),
        [
            (false, 1, 2),
            (true, 2, 4),
            (false, 4, 8),
            (true, 8, 9),
            (false, 9, 10)
        ]
    );
    let gap = &t.stretches[2];
    let line: Vec<[f64; 2]> = points[3..8]
        .iter()
        .map(|&p| degrees(p))
        .map(|(lat, lon)| [lon, lat])
        .collect();
    assert_eq!(gap.geometry, line);
    assert!((gap.distance - 297).abs() <= 1, "{}", gap.distance);
    assert_eq!((gap.duration, gap.maneuvers.len()), (None, 0));
    assert!(t.points[4].edge_id.is_none() && t.points[4].matched_lon.is_none());
    for s in [&t.stretches[1], &t.stretches[3]] {
        let ends = [&s.maneuvers[0], &s.maneuvers[s.maneuvers.len() - 1]];
        assert_eq!(ends.map(|m| m.r#type.name()), ["depart", "arrive"]);
        assert_eq!(ends[0].name.as_deref(), Some("Second Street"));
        let seconds: i32 = s.maneuvers.iter().map(|m| m.duration).sum();
        assert_eq!(Some(seconds), s.duration);
    }

    let json = Json::read(&osrm_match(&net, &t, &OsrmParams::default()).unwrap());
    assert_eq!(json.at("code").str(), "Ok");
    assert_eq!(json.at("matchings").list().len(), 2);
    let told: Vec<String> = json
        .at("tracepoints")
        .list()
        .iter()
        .map(|p| match p {
            Json::Null => "-".into(),
            p => {
                assert_eq!(p.at("name").str(), "Second Street");
                let index = match p.at("waypoint_index") {
                    Json::Null => "null".into(),
                    n => n.number().to_string(),
                };
                format!("{} {index}", p.at("matchings_index").number())
            }
        })
        .collect();
    let expected = [
        "-", "0 0", "0 null", "0 1", "-", "-", "-", "1 0", "1 1", "-",
    ];
    assert_eq!(told, expected);
}

/// A road with no way to the one before it.
#[test]
fn two_points_with_no_way_between_them() {
    let mut town = blocks();
    // over First Street, no junction with it
    town.way(
        "highway=motorway|oneway=yes|name=Motorway",
        &[(250.0, 1500.0), (250.0, 300.0), (250.0, -300.0)],
    );
    let net = town.network(false);
    let points = [
        (120.0, 0.0),
        (180.0, 0.0),
        (240.0, 0.0),
        (250.0, -60.0),
        (250.0, -120.0),
        (250.0, -180.0),
    ];
    let t = matched_to(&net, &points);
    assert_eq!(parts(&t), [(true, 1, 3), (false, 3, 4), (true, 4, 6)]);
    assert_eq!(way(&net, &t.stretches[2]), [(250, 300), (250, -300)]);
}

#[test]
fn a_path_across_a_street_does_not_follow_it() {
    let net = blocks().network(false);
    let points: Vec<At> = (-6..=2).map(|k| (150.0, 20.0 * f64::from(k))).collect();
    let t = matched_to(&net, &points);
    assert_eq!(parts(&t), [(false, 1, 9)]);
}

/// One-way streets are driven their way, and turn restrictions are kept.
#[test]
fn the_way_obeys_the_signs() {
    let mut town = blocks();
    town.ways[0].0.push(("oneway".into(), "yes".into()));
    let net = town.network(false);
    // against the one way: there is no such way, or none short enough
    let t = matched_to(&net, &[(290.0, 0.0), (260.0, 0.0), (230.0, 0.0)]);
    assert_eq!(parts(&t), [(false, 1, 3)]);

    // a right turn, and the same where there is a sign against it: the car
    // goes past the junction and turns round
    let through = |sign: bool| {
        let mut town = Town::default();
        let from = town.way(
            "highway=residential",
            &[(0.0, -300.0), (0.0, -100.0), (0.0, 0.0)],
        );
        let to = town.way(
            "highway=residential",
            &[(0.0, 0.0), (100.0, 0.0), (300.0, 0.0)],
        );
        town.way(
            "highway=residential",
            &[(0.0, 0.0), (-100.0, 0.0), (-300.0, 0.0)],
        );
        if sign {
            town.restrictions
                .push(("no_right_turn", from, (0.0, 0.0), to));
        }
        let net = town.network(false);
        assert_eq!(net.n_restrictions(), usize::from(sign));
        let mut p = MatchParams::default();
        p.gps_accuracy = 3.0;
        let t = matched_with(&net, &[(0.0, -20.0), (90.0, 0.0)], &p);
        way(&net, &t.stretches[0])
    };
    assert_eq!(through(false), [(0, -100), (0, 0), (100, 0)]);
    let round = [(0, -100), (0, 0), (-100, 0), (0, 0), (100, 0)];
    assert_eq!(through(true), round);
}

#[test]
fn traces_of_no_length_and_none() {
    let net = blocks().network(true);
    let none = matched_to(&net, &[]);
    assert!(none.stretches.is_empty() && none.points.is_empty());
    let no_match = r#"{"code":"NoMatch","message":"Could not match the trace."}"#;
    assert_eq!(
        osrm_match(&net, &none, &OsrmParams::default()).unwrap(),
        no_match
    );
    // a point says nothing of a way
    let one = matched_to(&net, &[(150.0, 0.0)]);
    assert_eq!(parts(&one), [(false, 1, 1)]);
    assert_eq!(one.stretches[0].geometry.len(), 2);
    assert_eq!(one.stretches[0].distance, 0);
    // nor does standing still: a stretch of no length
    let still = matched_to(&net, &[(150.0, 0.0); 5]);
    assert_eq!(parts(&still), [(true, 1, 5)]);
    let s = &still.stretches[0];
    assert_eq!((s.distance, s.edge_ids.len(), s.geometry.len()), (0, 1, 2));
    assert!(match_trace(&net, &[], &MatchParams::default())
        .unwrap()
        .is_empty());
}

#[track_caller]
fn refused(net: &StreetNetwork, traces: &[Trace], p: &MatchParams, why: &str) {
    match match_trace(net, traces, p) {
        Err(RouteError::Invalid(m)) => assert!(m.contains(why), "{m}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn what_is_refused() {
    let net = blocks().network(false);
    let line = [trace(&[(100.0, 0.0), (200.0, 0.0)])];
    let with = |change: &dyn Fn(&mut MatchParams)| {
        let mut p = MatchParams::default();
        change(&mut p);
        p
    };
    for mode in [Mode::Walk, Mode::Bicycle] {
        refused(&net, &line, &with(&|p| p.mode = mode), "is not supported");
    }
    for x in [0.0, -1.0, 1000.5, f64::NAN, f64::INFINITY] {
        refused(&net, &line, &with(&|p| p.radius = x), "radius must be");
        refused(
            &net,
            &line,
            &with(&|p| p.gps_accuracy = x),
            "gps_accuracy must",
        );
    }
    for x in [1e-200, 1e-154, 0.0099] {
        let p = with(&|p| p.gps_accuracy = x);
        refused(&net, &line, &p, "gps_accuracy must be from 0.01 to 1000");
    }
    refused(&net, &line, &with(&|p| p.directions = true), "street_names");
    for bad in [
        (f64::NAN, 0.0),
        (0.0, f64::INFINITY),
        (90.1, 0.0),
        (0.0, -180.1),
    ] {
        let t = Trace::new("ride", vec![(0.0, 0.0), bad]);
        refused(
            &net,
            &[t],
            &MatchParams::default(),
            "point 2 of trace \"ride\"",
        );
    }
    let p = MatchParams::default();
    p.cancel.cancel();
    assert!(matches!(
        match_trace(&net, &line, &p),
        Err(RouteError::Cancelled)
    ));
}

/// Totals that the tables have no room for are errors, in a gap and along the
/// streets; what there is room for is right.
#[test]
fn totals_beyond_what_there_is_room_for() {
    let net = blocks().network(false);
    let fro = |n: usize| -> Trace {
        let points = (0..n).map(|k| (0.0, if k % 2 == 0 { -45.0 } else { 45.0 }));
        Trace::new("to and fro", points.collect())
    };
    let p = MatchParams::default();
    let most = match_trace(&net, &[fro(201)], &p).unwrap();
    assert_eq!(most[0].stretches[0].distance, 2_000_393_414);
    let why = "trace \"to and fro\" has a stretch of 2200432756 metres, more than the 2147483647";
    refused(&net, &[fro(221)], &p, why);

    // to and fro a street of 90 km at 1 cm/s
    let mut town = Town::default();
    town.way("highway=residential", &[(0.0, 0.0), (90_000.0, 0.0)]);
    let net = town.network(false);
    let ends = [(100.0, 0.0), (89_900.0, 0.0)];
    let points: Vec<At> = (0..300).map(|k| ends[k % 2]).collect();
    let mut p = MatchParams::default();
    p.scenario.car_speed_scale = 0.001;
    let most = match_trace(&net, &[trace(&points[..200])], &p).unwrap();
    assert_eq!(parts(&most[0]), [(true, 1, 200)]);
    assert!(most[0].stretches[0].duration.unwrap() > 1_900_000_000);
    refused(
        &net,
        &[trace(&points)],
        &p,
        " seconds, more than the 2147483647",
    );
}

/// The least accuracy there is, and the nearest street one with no way to it.
#[test]
fn the_least_accuracy() {
    let mut town = Town::default();
    town.way(
        "highway=residential|oneway=yes",
        &[(0.0, 0.0), (400.0, 0.0)],
    );
    let bends = [(250.0, 100.0), (220.0, 12.0), (180.0, 12.0), (150.0, 100.0)];
    let mut beside = vec![(300.0, 400.0)];
    beside.extend(bends);
    beside.push((100.0, 400.0));
    town.way("highway=residential|oneway=yes", &beside);
    town.bends = bends.to_vec();
    let net = town.network(false);
    let mut p = MatchParams::default();
    p.gps_accuracy = thresholds::LEAST_ACCURACY_M;
    let t = matched_with(&net, &[(100.0, 0.0), (200.0, 7.0)], &p);
    assert_eq!(parts(&t), [(true, 1, 2)]);
    assert_eq!(t.stretches[0].edge_ids, [0]);
}

/// What the OSRM text cannot be made of.
#[test]
fn a_matched_trace_without_what_osrm_needs() {
    let net = blocks().network(true);
    let line = [(120.0, 0.0), (290.0, 0.0)];
    let why =
        |net: &StreetNetwork, t: &MatchedTrace| match osrm_match(net, t, &OsrmParams::default()) {
            Err(RouteError::Invalid(m)) => m,
            other => panic!("{other:?}"),
        };
    assert!(why(&net, &matched_to(&net, &line)).contains("no maneuvers"));
    let mut p = MatchParams::default();
    p.directions = true;
    p.drop_geometry = true;
    let bare = matched_with(&net, &line, &p);
    assert!(bare.stretches[0].geometry.is_empty());
    assert!(why(&net, &bare).contains("no lines"));
    p.drop_geometry = false;
    let mut t = matched_with(&net, &line, &p);
    assert!(why(&blocks().network(false), &t).contains("street_names"));
    t.points[1].edge_id = Some(1 << 30);
    assert!(why(&net, &t).contains("not of this network"));
}
