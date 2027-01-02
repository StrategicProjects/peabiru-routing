//! Trips from and to the junctions of a town: the streets that they leave
//! by and arrive at, by the search and by the car hierarchy.

use super::*;
use crate::itinerary::geom::line_length_raw;

/// The rows from one place to another by the search and by the hierarchy,
/// which are the same.
fn both_ways(town: &Town, from: At, to: At, p: &DrivingParams) -> Vec<Maneuver> {
    let net = town.network(true);
    let mut fast = net.clone();
    let (h, _) = CarHierarchy::of(&fast, 1, &CancelToken::new(), |_, _| ()).unwrap();
    fast.car_hierarchy = Some(std::sync::Arc::new(h));
    let [a, b] = [&net, &fast].map(|net| {
        let mut all = driving_directions(net, &[degrees(from)], &[degrees(to)], p).unwrap();
        all.pop().unwrap()
    });
    assert_eq!(a, b, "{from:?} to {to:?}");
    a
}

/// What is driven: metres, seconds, and the metres of the line.
fn driven(rows: &[Maneuver]) -> (i32, i32, i32) {
    let along = |m: &Maneuver| line_length_raw(&m.geometry);
    (
        rows.iter().map(|m| m.distance).sum(),
        rows.iter().map(|m| m.duration).sum(),
        java_round(rows.iter().map(along).sum()) as i32,
    )
}

/// The junction that a one-way street ends at where it starts is reached
/// without going round it.
#[test]
fn a_one_way_loop_is_not_gone_round_at_its_junction() {
    let j = (0.0, 0.0);
    for radius in [40.0, 1.0] {
        let (p, q) = ((radius, radius), (-radius, radius));
        for way in ["oneway=yes", "oneway=-1", "junction=roundabout"] {
            let mut t = Town::default();
            // (the point meets the street drawn first)
            t.way(
                &format!("highway=residential|name=Laco|{way}"),
                &[j, p, q, j],
            );
            t.way("highway=residential|name=Rua", &[(0.0, -300.0), j]);
            t.bends.extend([p, q]);
            let net = t.network(true);
            let at = find_split_driving(&net, 0.0, 0.0, &mut Vec::new()).unwrap();
            assert!(is_one_way(&net, &at) && at.vertex0 == at.vertex1);
            let rows = both_ways(&t, (0.0, -200.0), j, &DrivingParams::default());
            assert_eq!(driven(&rows), (200, 17, 200), "{way}, {radius} m");
            // into the loop it is still that way round
            if radius > 1.0 {
                let into = both_ways(&t, (0.0, -200.0), (40.0, 39.0), &DrivingParams::default());
                let round = if way == "oneway=-1" { 335 } else { 255 };
                assert!(
                    (driven(&into).0 - round).abs() < 4,
                    "{way}: {:?}",
                    driven(&into)
                );
            }
        }
    }
}

/// A junction where a one-way street starts: the car takes the street that
/// serves the trip, and the one that its bearing is of when it has one.
#[test]
fn a_car_at_a_junction_leaves_by_any_street() {
    let j = (0.0, 0.0);
    let mut t = Town::default();
    t.way(
        "highway=residential|name=Unica|oneway=yes",
        &[j, (0.0, 1000.0)],
    );
    t.way(
        "highway=residential|name=Rua Sul",
        &[
            (-300.0, 0.0),
            j,
            (600.0, 0.0),
            (600.0, 1000.0),
            (0.0, 1000.0),
        ],
    );
    let p = DrivingParams::default();
    let (to, way) = ((200.0, 0.0), ["depart: Rua Sul", "arrive: Rua Sul"]);
    let told = |rows: &[Maneuver]| rows.iter().map(text).collect::<Vec<_>>();
    // at the junction, or off it where it is the nearest place
    for (from, metres) in [(j, 200), ((-0.5, 0.0), 201)] {
        let rows = both_ways(&t, from, to, &p);
        assert_eq!(
            (told(&rows), driven(&rows).0),
            (way.map(String::from).into(), metres)
        );
        assert_eq!(rows[0].bearing_after, Some(90));
    }
    // (1,000 m up the one-way street, 600 m across, 1,000 down and 400 back)
    let moving = |degrees: f64| DrivingParams {
        bearings: vec![Some(Bearing::new(degrees))],
        ..DrivingParams::default()
    };
    let round = driven(&both_ways(&t, j, to, &moving(0.0))).0;
    assert!((round - 3_000).abs() < 3, "{round}");
    assert_eq!(driven(&both_ways(&t, j, to, &moving(90.0))).0, 200);
    // to the junction itself there is nothing to drive, whatever streets
    // start there
    let still = both_ways(&t, j, j, &p);
    assert_eq!((still.len(), driven(&still)), (2, (0, 0, 0)));
    // from one junction to another, and back against the one-way street
    let up = both_ways(&t, j, (0.0, 1000.0), &p);
    assert_eq!(
        (told(&up)[0].as_str(), driven(&up).0),
        ("depart: Unica", 1_000)
    );
    let down = both_ways(&t, (0.0, 1000.0), j, &p);
    assert_eq!(
        (told(&down)[0].as_str(), driven(&down).0),
        ("depart: Rua Sul", 2_200)
    );
}

/// A car that stands at a junction has come by no street: no turn from one
/// takes time, and no restriction of one is in its way.
#[test]
fn a_car_at_a_junction_has_come_by_no_street() {
    let j = (0.0, 0.0);
    let mut t = Town::default();
    let a = t.way("highway=residential|name=Rua A", &[j, (0.0, -300.0)]);
    let b = t.way("highway=residential|name=Rua B", &[(-300.0, 0.0), j]);
    t.way("highway=residential|name=Rua C", &[j, (300.0, 0.0)]);
    t.restrictions.push(("no_left_turn", a, j, b));
    let p = DrivingParams::default();
    for (to, name) in [
        ((-200.0, 0.0), "Rua B"),
        ((200.0, 0.0), "Rua C"),
        ((0.0, -200.0), "Rua A"),
    ] {
        let rows = both_ways(&t, j, to, &p);
        let told: Vec<String> = rows.iter().map(text).collect();
        assert_eq!(told, [format!("depart: {name}"), format!("arrive: {name}")]);
        assert_eq!(driven(&rows), (200, 17, 200));
    }
}

/// A junction of unpaved streets alone is as any other place on one of them:
/// the car goes along the one that serves the trip best and turns either way
/// at its end, as it does with nothing to keep off.
#[test]
fn a_car_at_a_junction_of_unpaved_streets_turns_either_way_at_their_end() {
    use crate::street::features::{RoadFeatures, UNPAVED};
    let j = (0.0, 0.0);
    let mut t = Town::default();
    t.way(
        "highway=residential|name=Terra",
        &[(0.0, 50.0), j, (0.0, -300.0)],
    );
    t.way("highway=residential|name=Beco", &[j, (-200.0, 0.0)]);
    // a paved street across the end of Terra, a long block to the west, and
    // to the east a short one
    t.way(
        "highway=residential|name=Calma",
        &[
            (-1500.0, 50.0),
            (-800.0, 50.0),
            (0.0, 50.0),
            (30.0, 50.0),
            (900.0, 50.0),
        ],
    );
    t.way(RES, &[(-800.0, 50.0), (-800.0, 400.0)]);
    t.way(RES, &[(30.0, 50.0), (30.0, 400.0)]);
    let mut net = t.network(true);
    let names = net.names.clone().unwrap();
    let unpaved = |k: usize| matches!(names.edge(2 * k).name, Some("Terra" | "Beco"));
    let marks = |k: usize| (u8::from(unpaved(k)) * UNPAVED, 0);
    let marks: Vec<(u8, u8)> = (0..net.pair_from.len()).map(marks).collect();
    net.features = Some(RoadFeatures::of_pairs(marks.into_iter()));
    net.find_parts_of(4);
    let mut fast = net.clone();
    let (h, _) = CarHierarchy::of(&fast, 1, &CancelToken::new(), |_, _| ()).unwrap();
    fast.car_hierarchy = Some(std::sync::Arc::new(h));
    for (to, metres) in [((-1200.0, 50.0), 1_250), ((700.0, 50.0), 750)] {
        let all = [&net, &fast].map(|net| {
            [vec![], vec![RoadFeature::Unpaved]].map(|avoid| {
                let p = DrivingParams {
                    avoid,
                    ..DrivingParams::default()
                };
                let (o, d) = ([degrees(j)], [degrees(to)]);
                driving_directions(net, &o, &d, &p).unwrap().remove(0)
            })
        });
        assert_eq!(all[0], all[1]);
        let [free, keeping] = &all[0];
        assert_eq!(driven(free).0, metres);
        assert_eq!(free, keeping);
        assert_eq!(keeping[0].unpaved_distance, Some(50));
        assert_eq!(keeping[0].not_avoided, []);
    }
}

/// With a toll to keep off, a street that starts at the junction and has one
/// is entered as any other would be: not while there is another way, and told
/// as what could not be avoided when there is none.
#[test]
fn a_car_at_a_junction_keeps_off_the_streets_there() {
    use crate::street::features::RoadFeatures;
    let j = (0.0, 0.0);
    let mut t = Town::default();
    t.way("highway=residential|name=Pedagio", &[j, (1000.0, 0.0)]);
    t.way(
        "highway=residential|name=Volta",
        &[
            j,
            (0.0, 500.0),
            (1000.0, 500.0),
            (1000.0, 0.0),
            (1500.0, 0.0),
        ],
    );
    let mut net = t.network(true);
    let names = net.names.clone().unwrap();
    let toll = |k: usize| u8::from(names.edge(2 * k).name == Some("Pedagio")) * TOLL;
    let marks: Vec<(u8, u8)> = (0..net.pair_from.len()).map(|k| (toll(k), 0)).collect();
    net.features = Some(RoadFeatures::of_pairs(marks.into_iter()));
    net.find_parts_of(40);
    let mut fast = net.clone();
    let (h, _) = CarHierarchy::of(&fast, 1, &CancelToken::new(), |_, _| ()).unwrap();
    fast.car_hierarchy = Some(std::sync::Arc::new(h));
    let drive = |to: At, minutes: i32| {
        let p = DrivingParams {
            avoid: vec![RoadFeature::Toll],
            max_trip_duration: minutes,
            ..DrivingParams::default()
        };
        let [a, b] = [&net, &fast]
            .map(|net| driving_directions(net, &[degrees(j)], &[degrees(to)], &p).unwrap());
        assert_eq!(a, b);
        let first = a[0][0].clone();
        (driven(&a[0]).0, first.toll_distance, first.not_avoided)
    };
    assert_eq!(drive((1200.0, 0.0), 120), (2_200, Some(0), vec![]));
    assert_eq!(
        drive((1200.0, 0.0), 2),
        (1_200, Some(1_000), vec![RoadFeature::Toll])
    );
    // the street of the destination may have what it has
    assert_eq!(drive((400.0, 0.0), 120), (400, Some(400), vec![]));
}

/// The steps left without those at the ends that take a car less than a
/// metre from there: as summing each start and each end of the path anew
/// tells, which takes the square of its steps.
#[test]
fn the_steps_driven() {
    let net = cross("residential").network(true);
    let split = find_split(&net, 0.0, 0.0, Mode::Car, &mut Vec::new()).unwrap();
    let path = |mm: Vec<i32>| StreetPath {
        steps: mm
            .into_iter()
            .map(|mm| PathStep {
                edge: 0,
                seconds: 0,
                mm,
            })
            .collect(),
        origin: split,
        destination: split,
    };
    let mut rng = crate::street::link::tests::Rng(7);
    let mut alone = 0;
    for _ in 0..3000 {
        let n = 1 + (rng.next() % 8) as usize;
        let mm = (0..n).map(|_| [0, 1, 300, 600, 999, 1000, 5000][(rng.next() % 7) as usize]);
        let path = path(mm.collect());
        let first = (1..=n).rev().find(|&k| path.mm(0, k) < 1000).unwrap_or(0);
        let end = (0..n).find(|&k| path.mm(k, n) < 1000).unwrap_or(n);
        let driven = path.driven(1000);
        if first < end {
            assert_eq!(driven, first..end, "{path:?}");
        } else {
            alone += 1;
            assert_eq!(driven.len(), 1, "{path:?}");
            let most = path.steps.iter().map(|s| s.mm).max().unwrap();
            assert_eq!(path.steps[driven.start].mm, most, "{path:?}");
        }
    }
    assert!(alone > 100);
    // (minutes, by the square)
    let long = path(
        vec![0; 10]
            .into_iter()
            .chain(vec![20_000; 1_000_000])
            .collect(),
    );
    assert_eq!(long.driven(1000), 10..1_000_010);
}

/// A trip of more millimetres than an `i32` holds: each of its steps has
/// those of its street.
#[test]
fn a_trip_of_more_than_two_thousand_kilometres() {
    let mut t = Town::default();
    let road: Vec<At> = (0..46).map(|k| (60_000.0 * f64::from(k), 0.0)).collect();
    t.way("highway=primary|name=BR-1", &road);
    let p = DrivingParams {
        max_trip_duration: 50_000,
        max_car_time: 50_000,
        ..DrivingParams::default()
    };
    let (from, to) = ((10.0, 0.0), (2_690_000.0, 0.0));
    let rows = both_ways(&t, from, to, &p);
    assert_eq!(rows.len(), 2);
    let (metres, _, line) = driven(&rows);
    assert_eq!(metres, line);
    assert!(metres > i32::MAX / 1000, "{metres} m");

    let net = t.network(true);
    let ip = p.itinerary();
    let drive = Drive {
        bearing: None,
        search: true,
    };
    let (o, d) = (degrees(from), degrees(to));
    let path = car_path(&net, &ip, o, d, &mut Vec::new(), drive);
    let (path, _) = path.ok().unwrap().unwrap();
    for step in &path.steps[1..path.steps.len() - 1] {
        assert_eq!(step.mm, net.pair_length_mm[step.edge as usize / 2]);
    }
    // (the lengths of the streets and of the lines are of spheres that differ)
    let all = path.mm(0, path.steps.len()) / 1000;
    let apart = (all - i64::from(metres)).abs();
    assert!(apart < i64::from(metres) / 500, "{all} m, {metres} m");
}
