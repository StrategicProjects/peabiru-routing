//! Traces made of the lines of car itineraries on the São Paulo sample.

use super::*;
use crate::guidance::tests::scattered;
use crate::itinerary::{compacted, detailed_itineraries_noted, ItineraryParams};
use crate::street::flags::ALLOWS_CAR;
use crate::street::link::{find_split_driving, tests::Rng};

/// Points along a line every `step` metres, each up to `off` metres away
/// from it to the north or the south, and to the east or the west.
fn every(line: &[(f64, f64)], step: f64, off: f64, rng: &mut Rng) -> Vec<(f64, f64)> {
    let mut out = Vec::new();
    let mut left = 0.0;
    for w in line.windows(2) {
        let d = hidden::metres(w[0], w[1]);
        let mut at = left;
        while at < d {
            let part = at / d;
            let mut moved = |a: f64, b: f64| {
                let place = a + part * (b - a);
                place + (rng.unit() - 0.5) * 2.0 * off / 111_000.0
            };
            out.push((moved(w[0].0, w[1].0), moved(w[0].1, w[1].1)));
            at += step;
        }
        left = at - d;
    }
    out.push(line[line.len() - 1]);
    out
}

#[test]
fn the_lines_of_itineraries_give_their_edges_back() {
    let Some(dir) = crate::sample_data::spo() else {
        return;
    };
    let mut build = crate::BuildOptions::default();
    build.street_names = true;
    let network = crate::build_from_dir(dir, &build).unwrap();
    let net = network.street();
    const N: usize = 400;
    let points = scattered(net, 2 * N);
    let p = ItineraryParams {
        mode: Mode::Car,
        osm_link_ids: true,
        ..Default::default()
    };
    let (its, _) = detailed_itineraries_noted(net, None, &points[..N], &points[N..], &p).unwrap();
    let legs: Vec<_> = its
        .iter()
        .filter_map(|v| v.first())
        .map(|it| &it.legs[0])
        .filter(|leg| leg.edge_ids.len() > 1)
        .collect();
    assert!(legs.len() > 350);
    let lines: Vec<Vec<(f64, f64)>> = legs
        .iter()
        .map(|leg| leg.geometry.iter().map(|p| (p[1], p[0])).collect())
        .collect();
    // an itinerary has the edges of a roundabout, and those driven twice, once
    let same = |t: &MatchedTrace, i: usize| {
        let edges = t.stretches.iter().flat_map(|s| &s.edge_ids);
        let edges: Vec<(u32, Mode)> = edges.map(|&e| (e, Mode::Car)).collect();
        t.stretches.len() == 1 && compacted(net, &edges).edges == legs[i].edge_ids
    };
    let mut rng = Rng(99);
    // step (0: the line as it is), noise, accuracy, the least share the same
    for (step, off, accuracy, least) in [
        (0.0, 0.0, 5.0, 100.0),
        (0.0, 0.0, 10.0, 99.0),
        (10.0, 0.0, 10.0, 95.0),
        (50.0, 0.0, 10.0, 95.0),
        (250.0, 0.0, 10.0, 80.0),
        (1000.0, 0.0, 10.0, 65.0),
        (20.0, 5.0, 10.0, 78.0),
        (20.0, 10.0, 10.0, 65.0),
    ] {
        let traces: Vec<Trace> = lines
            .iter()
            .enumerate()
            .map(|(i, line)| {
                let points = if step > 0.0 {
                    every(line, step, off, &mut rng)
                } else {
                    line.clone()
                };
                Trace::new(i.to_string(), points)
            })
            .collect();
        let mut p = MatchParams::default();
        p.gps_accuracy = accuracy;
        p.directions = true;
        let all = match_trace(net, &traces, &p).unwrap();
        for (t, trace) in all.iter().zip(&traces) {
            assert_eq!(t.id, trace.id);
            assert_holds_together(net, t, trace.points.len());
            for s in t.stretches.iter().filter(|s| s.matched) {
                let sums = s.maneuvers.iter().fold((0, 0), |(m, sec), row| {
                    (m + row.distance, sec + row.duration)
                });
                assert!((sums.0 - s.distance).unsigned_abs() as usize <= s.maneuvers.len());
                assert_eq!(Some(sums.1), s.duration);
            }
            osrm_match(net, t, &OsrmParams::default()).unwrap();
        }
        let good = (0..all.len()).filter(|&i| same(&all[i], i)).count();
        let share = 100.0 * good as f64 / all.len() as f64;
        assert!(share >= least, "every {step} m, off {off} m: {share:.1}%");
        // the threads change nothing
        p.n_threads = 1;
        assert!(match_trace(net, &traces, &p).unwrap() == all);
    }
}

/// The line of the directions of a trip, matched, is as long as they say and
/// takes their time, but for the seconds on foot at its ends.
#[test]
fn a_matched_line_takes_the_time_of_its_trip() {
    let Some(dir) = crate::sample_data::spo() else {
        return;
    };
    let mut build = crate::BuildOptions::default();
    build.street_names = true;
    let network = crate::build_from_dir(dir, &build).unwrap();
    let net = network.street();
    let points = scattered(net, 600);
    let mut p = crate::DrivingParams::default();
    // the points are up to 1.6 km from the streets: nothing at this speed
    p.walk_speed = 5000.0;
    let trips =
        crate::guidance::driving_directions(net, &points[..300], &points[300..], &p).unwrap();
    let (mut compared, mut turns) = (0, 0);
    for (pair, rows) in trips.iter().enumerate() {
        if rows.is_empty() {
            continue;
        }
        let line = rows.iter().flat_map(|m| &m.geometry);
        let line: Vec<(f64, f64)> = line.map(|p| (p[1], p[0])).collect();
        let mut p = MatchParams::default();
        p.gps_accuracy = 2.0;
        let t = match_trace(net, &[Trace::new("", line)], &p).unwrap();
        let [s] = &t[0].stretches[..] else {
            panic!("{t:?}")
        };
        let metres: i32 = rows.iter().map(|m| m.distance).sum();
        let seconds: i32 = rows.iter().map(|m| m.duration).sum();
        assert!(
            (metres - s.distance).abs() <= 2 + rows.len() as i32,
            "{metres} {s:?}"
        );
        // a street that a trip ends on for less than a metre is left out,
        // and with it the turn onto it, 10 or 30 seconds: so at both ends.
        // Turning back, 90, is where the destination is at the junction that
        // a one-way street leaves, and the car comes the other way
        let more = seconds - s.duration.unwrap();
        let back = (90..=95).contains(&more) && {
            let (lat, lon) = points[300 + pair];
            let end = find_split_driving(net, lat, lon, &mut Vec::new()).unwrap();
            let open = |e: u32| net.edge_flags[e as usize] & ALLOWS_CAR != 0;
            open(end.edge) != open(end.edge + 1) && end.distance0_mm.min(end.distance1_mm) < 1000
        };
        assert!(
            (-1..=5).contains(&more) || (10..=70).contains(&more) || back,
            "{more} {s:?}"
        );
        turns += usize::from(more > 5);
        compared += 1;
    }
    assert!(
        compared > 250 && turns < compared / 3,
        "{turns} of {compared}"
    );
}

/// Three traces kept as they came out, to see any change of the answers.
#[test]
fn frozen_traces() {
    let Some(dir) = crate::sample_data::spo() else {
        return;
    };
    let network = crate::build_from_dir(dir, &crate::BuildOptions::default()).unwrap();
    let net = network.street();
    let p = ItineraryParams {
        mode: Mode::Car,
        ..Default::default()
    };
    let (from, to) = ([(-23.5563, -46.6290)], [(-23.5677, -46.6421)]);
    let (its, _) = detailed_itineraries_noted(net, None, &from, &to, &p).unwrap();
    let line: Vec<(f64, f64)> = its[0][0].legs[0]
        .geometry
        .iter()
        .map(|p| (p[1], p[0]))
        .collect();
    let mut rng = Rng(5);
    let mut told = Vec::new();
    for (step, off, away) in [(15.0, 12.0, 0.0), (400.0, 0.0, 0.0), (30.0, 5.0, 0.01)] {
        let mut points = every(&line, step, off, &mut rng);
        // a part of it off the network
        let n = points.len();
        for p in &mut points[n / 3..n / 2] {
            p.0 -= away;
        }
        let t = match_trace(net, &[Trace::new("", points)], &MatchParams::default());
        for s in &t.unwrap()[0].stretches {
            let ends = (s.first_point, s.last_point);
            told.push(format!(
                "{ends:?} {} m {:?} s {}",
                s.distance,
                s.duration,
                s.edge_id_list()
            ));
        }
    }
    // by lines: a checkout may give the file other line endings
    let frozen: Vec<&str> = include_str!("frozen.txt").lines().collect();
    assert_eq!(told, frozen, "\n{}\n", told.join("\n"));
}
