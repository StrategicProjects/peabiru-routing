//! The features through what is done to a network, and what is told of them.

// the parameters are set as a caller outside the crate has to set them
#![allow(clippy::field_reassign_with_default)]

use super::*;
use crate::street::build::{network_from_extract_as, BuildOptions};
use crate::street::link::tests::{jittered_grid, Rng};
use crate::street::parkride::get_or_create_vertex_near;
use crate::{
    DrivingParams, ItineraryParams, Maneuver, Mode, Network, OsrmParams, Scenario, TransitLayer,
};

const N: usize = 14;
const STEP: f64 = 0.002;

/// A town whose ways to the east all have a toll, and every third street is
/// unpaved.
fn town(hierarchy: bool) -> Network {
    let mut ex = jittered_grid(&mut Rng(21), N, -8.0, -35.0, STEP);
    for way in &mut ex.ways {
        let mut add = |k: &str, v: &str| way.tags.0.push((k.into(), v.into()));
        let (line, vertical) = ((way.id - 1) as usize % N, way.id > N as i64);
        add("name", &format!("Rua {}", way.id));
        add("surface", if line % 3 == 1 { "gravel" } else { "asphalt" });
        if !vertical {
            add("toll", "yes");
        }
    }
    let how = BuildOptions {
        road_features: true,
        street_names: true,
        car_hierarchy: hierarchy,
        ..BuildOptions::default()
    };
    let mut street = network_from_extract_as(ex, &how);
    street.find_parts_of(60);
    let mut net = Network::new(street, TransitLayer::default());
    if hierarchy {
        net.make_car_hierarchy(1, &crate::CancelToken::new(), |_, _| ());
    }
    net
}

type Points = Vec<(f64, f64)>;

fn points(n: usize, seed: u64) -> (Points, Points) {
    let mut rng = Rng(seed);
    let span = STEP * (N - 1) as f64;
    let mut some = || {
        let point = |rng: &mut Rng| (-8.0 + rng.unit() * span, -35.0 + rng.unit() * span);
        (0..n).map(|_| point(&mut rng)).collect::<Points>()
    };
    (some(), some())
}

fn avoiding(marks: u8) -> DrivingParams {
    let mut p = DrivingParams::default();
    p.avoid = RoadFeature::of_marks(marks);
    p.n_threads = 1;
    p
}

/// The seconds and the metres of a trip: all, and those with each feature.
fn sums(rows: &[Maneuver]) -> Option<[i32; 5]> {
    (!rows.is_empty()).then(|| {
        let sum = |f: &dyn Fn(&Maneuver) -> i32| rows.iter().map(f).sum::<i32>();
        [
            sum(&|m| m.duration),
            sum(&|m| m.distance),
            sum(&|m| m.toll_distance.unwrap()),
            sum(&|m| m.ferry_distance.unwrap()),
            sum(&|m| m.unpaved_distance.unwrap()),
        ]
    })
}

#[test]
fn features_have_names_and_an_order() {
    let names: Vec<&str> = RoadFeature::ALL.iter().map(|f| f.name()).collect();
    assert_eq!(names, ["toll", "ferry", "unpaved"]);
    assert_eq!(RoadFeature::names(RoadFeature::ALL), "toll;ferry;unpaved");
    assert_eq!(RoadFeature::names(&[]), "");
    let all = |ban| given_up(ban).collect::<Vec<u8>>();
    assert_eq!(all(0), [0]);
    assert_eq!(all(TOLL | UNPAVED), [0, TOLL, UNPAVED, TOLL | UNPAVED]);
    assert_eq!(all(7), [0, 1, 2, 4, 3, 5, 6, 7]);
}

#[test]
fn a_network_without_features_avoids_nothing_and_tells_of_none() {
    let how = BuildOptions {
        street_names: true,
        ..BuildOptions::default()
    };
    let street = network_from_extract_as(jittered_grid(&mut Rng(21), N, -8.0, -35.0, STEP), &how);
    let net = Network::new(street, TransitLayer::default());
    assert!(!net.has_road_features() && town(false).has_road_features());
    let (from, to) = points(5, 2);
    let e = crate::driving_directions(&net, &from, &to, &avoiding(TOLL)).unwrap_err();
    assert!(e.to_string().contains("build it with road_features"), "{e}");
    let mut ip = ItineraryParams::default();
    (ip.mode, ip.avoid) = (Mode::Car, vec![RoadFeature::Ferry]);
    let e = crate::detailed_itineraries(&net, &from, &to, &ip).unwrap_err();
    assert!(e.to_string().contains("build it with road_features"), "{e}");
    ip.mode = Mode::Bicycle;
    let e = crate::detailed_itineraries(&town(false), &from, &to, &ip).unwrap_err();
    assert!(e.to_string().contains("avoid is for car trips"), "{e}");
    let rows = crate::driving_directions(&net, &from, &to, &avoiding(0)).unwrap();
    for m in rows.iter().flatten() {
        let metres = [m.toll_distance, m.ferry_distance, m.unpaved_distance];
        assert_eq!((metres, m.not_avoided.len()), ([None; 3], 0));
    }
    let osrm = crate::osrm_route(&rows[0], &OsrmParams::default()).unwrap();
    assert!(!osrm.contains("classes"));
}

/// The metres told are those of the streets of the trip, in the directions,
/// in the itinerary and in the other format; with the hierarchy and without.
#[test]
fn the_metres_told_are_those_of_the_streets() {
    let (plain, net) = (town(false), town(true));
    let (from, to) = points(60, 9);
    let (mut kept, mut left) = (0, 0);
    for ban in 0..SETS as u8 {
        let p = avoiding(ban);
        let rows = crate::driving_directions(&net, &from, &to, &p).unwrap();
        let other = crate::driving_directions(&plain, &from, &to, &p).unwrap();
        let mut ip = ItineraryParams::default();
        (ip.mode, ip.avoid, ip.osm_link_ids) = (Mode::Car, p.avoid.clone(), true);
        let trips = crate::detailed_itineraries(&net, &from, &to, &ip).unwrap();
        for ((rows, other), trips) in rows.iter().zip(&other).zip(&trips) {
            let secs = |r: &[Maneuver]| sums(r).map(|s| s[0]);
            assert_eq!(secs(rows), secs(other));
            let Some([_, _, toll, ferry, unpaved]) = sums(rows) else {
                assert!(trips.is_empty());
                continue;
            };
            assert_eq!(ferry, 0);
            for m in rows {
                let most = m
                    .toll_distance
                    .max(m.ferry_distance)
                    .max(m.unpaved_distance);
                assert!(most <= Some(m.distance) && m.not_avoided == rows[0].not_avoided);
            }
            let osrm = crate::osrm_route(rows, &OsrmParams::default()).unwrap();
            let steps = |f: &dyn Fn(&Maneuver) -> Option<i32>| {
                rows.iter().filter(|m| f(m) > Some(0)).count()
            };
            for (name, n) in [
                ("toll", steps(&|m| m.toll_distance)),
                ("unpaved", steps(&|m| m.unpaved_distance)),
            ] {
                assert_eq!(osrm.matches(&format!("\"{name}\"")).count(), n, "{osrm}");
            }
            assert!(!osrm.contains("\"ferry\""));

            let [trip] = &trips[..] else {
                panic!("one trip")
            };
            let metres = |mark: u8| {
                let edges = trip.legs[0].edge_ids.iter().map(|&e| e as usize);
                let edges = edges.filter(|&e| net.street().marks(e) & mark != 0);
                edges
                    .map(|e| f64::from(net.street().pair_length_mm[e / 2]) / 1000.0)
                    .sum::<f64>()
            };
            for (told, mark) in [
                (trip.toll_distance, TOLL),
                (trip.ferry_distance, FERRY),
                (trip.unpaved_distance, UNPAVED),
            ] {
                let (told, metres) = (f64::from(told.unwrap()), metres(mark));
                // (straight along a street it is not all of it)
                let along = trip.legs[0].edge_ids.len() == 1;
                let same = (told - metres).abs() <= 1.0 + 0.002 * metres;
                assert!(same || (along && told < metres), "{told} {metres}");
                assert!(told <= f64::from(trip.total_distance));
            }
            // given up is what was asked and is there
            for (feature, metres) in [(RoadFeature::Toll, toll), (RoadFeature::Unpaved, unpaved)] {
                if rows[0].not_avoided.contains(&feature) {
                    assert!(ban & feature.mark() != 0 && metres > 0);
                    left += 1;
                } else if ban & feature.mark() != 0 && metres == 0 {
                    kept += 1;
                }
            }
        }
    }
    println!("{kept} kept, {left} given up");
    assert!(kept > 50 && left > 20);
}

fn opened(bytes: &[u8]) -> Network {
    Network::open_bytes(crate::flat::tests::At::new(bytes, 0)).unwrap()
}

/// A network with features is the same saved, read and used where it is,
/// with the hierarchy and without, for cars alone and not.
#[test]
fn a_network_with_features_is_saved_whole() {
    let (from, to) = points(25, 4);
    for (hierarchy, car_only) in [(false, false), (true, false), (false, true), (true, true)] {
        let mut net = town(false);
        if car_only {
            let mut street = net.street().clone();
            // (before the large parts are known, as when it is built)
            street.features = Some(RoadFeatures {
                parts: Flat::default(),
                ..street.features.unwrap()
            });
            let mut street = crate::street::car_only::keep_what_a_car_needs(street, 1);
            street.find_parts_of(60);
            net = Network::new(street, TransitLayer::default());
        }
        if hierarchy {
            net.make_car_hierarchy(1, &crate::CancelToken::new(), |_, _| ());
        }
        let (whole, mapped) = (net.to_bytes(), net.to_mappable_bytes());
        let flags = 2 | u8::from(car_only);
        assert_eq!(whole[8..16], [3, 0, 0, 0, flags, 0, 0, 0]);
        assert_eq!(mapped[8..16], [4, 0, 0, 0, flags, 0, 0, 0]);
        let back = Network::from_bytes(&whole).unwrap();
        let other = Network::from_bytes(&mapped).unwrap();
        let open = opened(&mapped);
        open.verify().unwrap();
        let answers = |net: &Network| -> Vec<_> {
            let of = |ban| crate::driving_directions(net, &from, &to, &avoiding(ban)).unwrap();
            (0..SETS as u8).map(of).collect()
        };
        let want = answers(&net);
        for other in [&back, &other, &open] {
            crate::street::saved::same(net.street(), other.street()).unwrap();
            assert!(other.has_road_features());
            assert_eq!(answers(other), want);
            assert_eq!(other.to_bytes(), whole);
        }
        // the section and its flag go together
        for (bytes, flags) in [
            (&whole, flags ^ 2),
            (&mapped, flags ^ 2),
            (&whole, flags | 4),
        ] {
            let mut wrong = bytes.clone();
            wrong[12] = flags;
            assert!(Network::from_bytes(&wrong).is_err());
        }
    }
}

/// The large parts a network is built with are those of its streets, which
/// `verify` sees.
#[test]
fn large_parts_that_are_not_of_the_streets_are_found_out() {
    let mut street = town(false).street().clone();
    street.find_large_parts();
    assert!(street.check_large_parts().is_ok());
    let features = street.features.as_mut().unwrap();
    let e = (0..2 * features.pairs.len()).find(|&e| features.parts[e] & 4 != 0);
    features.parts[e.unwrap()] ^= 4;
    assert!(street.check_large_parts().is_err());
}

/// A scenario that closes the streets of a part has other large parts.
#[test]
fn a_scenario_that_closes_streets_has_its_own_large_parts() {
    let net = town(true);
    let mut scenario = Scenario::default();
    let ways: Vec<(i64, f32)> = (1..=N as i64 / 2).map(|way| (way, 0.0)).collect();
    scenario.car_speeds = crate::CarSpeeds::ScaleByWay(ways);
    let closed = scenario.apply(net.street()).unwrap().unwrap();
    assert!(closed.check_large_parts().is_ok());
    assert!(
        closed.features.as_ref().unwrap().parts != net.street().features.as_ref().unwrap().parts
    );
}

/// Splits and connectors: the parts of a street cut have its features, and
/// what comes from no way has none.
#[test]
fn a_cut_street_keeps_its_features() {
    let mut street = town(false).street().clone();
    let before = street.features.clone().unwrap();
    let old = street.pair_from.len();
    let (from, _) = points(30, 8);
    for p in from {
        get_or_create_vertex_near(&mut street, p.0, p.1, Mode::Walk);
    }
    let new = street.features.as_ref().unwrap();
    assert!(street.pair_from.len() > old + 10);
    for k in 0..street.pair_from.len() {
        let way = street.pair_way[k];
        let first = (0..old).find(|&j| street.pair_way[j] == way).unwrap();
        assert_eq!(new.pairs[k], before.pairs[first]);
        assert_eq!(new.parts.len(), street.n_edges());
    }
}
