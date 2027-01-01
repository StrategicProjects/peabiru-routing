//! What the tags say, and what they make of the speeds.

use super::*;
use crate::osm::pbf::{Extract, Tags};
use crate::street::build::{network_from_extract, network_from_extract_as};
use crate::street::flags::{ALLOWS_BIKE, ALLOWS_PEDESTRIAN, LINKABLE};
use crate::street::link::tests::{jittered_grid, Rng};
use crate::BuildOptions;

/// The group of a way by its tags, 0 when they say nothing.
fn group(kv: &[(&str, &str)]) -> u8 {
    WayNote::of(kv, &UntaggedStreets::default(), false).group()
}

#[test]
fn surfaces_are_grouped_by_their_words() {
    for (surface, want) in [
        ("asphalt", PAVED),
        ("Asphalt", PAVED),
        ("concrete:plates", PAVED),
        ("paving_stones", ROUGH),
        ("sett", ROUGH),
        ("unhewn_cobblestone", COBBLE),
        ("paralelep\u{ed}pedo", COBBLE),
        ("PARALELEP\u{cd}PEDO", COBBLE),
        ("compacted", COMPACTED),
        ("fine_gravel", COMPACTED),
        ("unpaved", GRAVEL),
        ("ripio", GRAVEL),
        ("dirt", EARTH),
        ("terra", EARTH),
        ("sand", SOFT),
        ("areia", SOFT),
        // the worst of several, those not known left out
        ("asphalt;gravel", GRAVEL),
        ("dirt/sand", SOFT),
        ("sand, asphalt", SOFT),
        ("asphalt;moon_dust", PAVED),
        ("ground;gravel", EARTH),
        ("concrete:lanes", PAVED),
        ("moon_dust", 0),
        ("", 0),
    ] {
        assert_eq!(group(&[("surface", surface)]), want, "{surface}");
    }
    for (grade, want) in [
        ("grade1", ROUGH),
        ("grade2", GRAVEL),
        ("grade3", EARTH),
        ("grade4", EARTH),
        ("grade5", SOFT),
        ("grade6", 0),
    ] {
        assert_eq!(group(&[("tracktype", grade)]), want, "{grade}");
        // only where the surface says nothing
        let both = [("tracktype", grade), ("surface", "asphalt")];
        assert_eq!(group(&both), PAVED);
        let both = [("tracktype", grade), ("surface", "moon_dust")];
        assert_eq!(group(&both), want);
    }
}

/// Every value there is comes back from the bits it is kept in.
#[test]
fn a_note_keeps_what_the_tags_say() {
    let mut untagged = UntaggedStreets {
        unpaved_below: (0..255).map(|i| (format!("class{i}"), i)).collect(),
    };
    untagged.check().unwrap();
    for (toll, ferry) in [(false, false), (true, false), (false, true), (true, true)] {
        let mut tags = vec![("smoothness", "impassable"), ("highway", "class254")];
        if toll {
            tags.push(("toll", "yes"));
        }
        let note = WayNote::of(&tags, &untagged, ferry);
        assert_eq!(
            note.marks(),
            u8::from(toll) * TOLL + u8::from(ferry) * FERRY
        );
        assert_eq!(note.is_ferry(), ferry);
        // (the sea has no surface)
        let of = |x: u8| if ferry { 0 } else { x };
        assert_eq!((note.smoothness(), note.row()), (of(6), of(255)));
        tags.push(("surface", "sand"));
        let note = WayNote::of(&tags, &untagged, ferry);
        assert_eq!((note.group(), note.row()), (of(SOFT), 0));
    }
    // every set of groups, by a word of each; and one of a track, or none
    let words = [
        "paved",
        "sett",
        "pedra",
        "compacted",
        "gravel",
        "dirt",
        "mud",
    ];
    for set in 1..1u32 << words.len() {
        let there = (0..7).filter(|i| set & (1 << i) != 0);
        let (value, want): (Vec<&str>, Vec<u8>) = there.map(|i| (words[i], i as u8 + 1)).unzip();
        let value = value.join(";");
        let tags = [("surface", &value[..]), ("highway", "class254")];
        let note = WayNote::of(&tags, &untagged, false);
        assert_eq!(note.groups().collect::<Vec<u8>>(), want, "{value}");
        assert_eq!((Some(&note.group()), note.row()), (want.last(), 0));
    }
    let groups = |tags: &[(&str, &str)]| -> Vec<u8> {
        WayNote::of(tags, &untagged, false).groups().collect()
    };
    assert_eq!(groups(&[("tracktype", "grade3")]), [EARTH]);
    assert_eq!(groups(&[("highway", "class254")]), []);
    let toll = |v| WayNote::of(&[("toll", v)], &untagged, false).marks();
    assert_eq!([toll("no"), toll("hgv"), toll("yes")], [0, 0, TOLL]);
    untagged.unpaved_below.push(("one more".into(), 1));
    assert!(untagged.check().unwrap_err().contains("256 classes"));
}

#[test]
fn ferries_take_cars_unless_they_say_not() {
    let ferry = |more: &[(&'static str, &'static str)]| {
        let mut tags = vec![("route", "ferry")];
        tags.extend(more);
        assert!(is_ferry(&tags));
        ferry_of(&tags, 1_000.0, true).0
    };
    let (yes, no) = ([true; 2], [false; 2]);
    for (tags, want) in [
        (&[][..], yes),
        (&[("motor_vehicle", "yes")], yes),
        (&[("motor_vehicle", "no")], no),
        (&[("access", "private")], no),
        (&[("access", "customers")], yes),
        (&[("access", "no"), ("motorcar", "yes")], yes),
        (&[("motor_vehicle", "yes"), ("motorcar", "no")], no),
        (&[("vehicle", "no"), ("foot", "yes")], no),
        (&[("foot", "yes")], no),
        (&[("foot", "yes"), ("bicycle", "yes")], no),
        (&[("bicycle", "designated")], no),
        (&[("foot", "yes"), ("motor_vehicle", "yes")], yes),
        (&[("foot", "yes"), ("hgv", "yes")], yes),
        (&[("foot", "no")], yes),
        (&[("oneway", "yes")], [true, false]),
        (&[("oneway", "-1")], [false, true]),
    ] {
        assert_eq!(ferry(tags), want, "{tags:?}");
    }
    assert!(!is_ferry(&[("route", "bus")]));
    assert!(!is_ferry(&[("route", "ferry"), ("proposed", "yes")]));
    assert!(!is_ferry(&[("route", "ferry"), ("construction", "yes")]));
}

/// A ferry that is a street as well, still to be built or gone, is none, and
/// its way is not in the network; one on a street that is there is.
#[test]
fn a_ferry_that_is_not_there_is_none() {
    let with = |k, v| [("route", "ferry"), (k, v)];
    for v in ["proposed", "construction", "abandoned", "removed"] {
        for k in ["highway", "cycleway"] {
            assert!(!is_ferry(&with(k, v)), "{k}={v}");
        }
    }
    assert!(is_ferry(&with("highway", "primary")));
    assert!(is_ferry(&with("cycleway", "lane")));
}

#[test]
fn a_crossing_takes_its_duration() {
    for (text, want) in [
        ("00:20", Some(1_200.0)),
        ("1:05", Some(3_900.0)),
        ("01:10:30", Some(4_230.0)),
        ("15", Some(900.0)),
        (" 7.5 ", Some(450.0)),
        ("PT20M", Some(1_200.0)),
        ("PT1H30M", Some(5_400.0)),
        ("PT45S", Some(45.0)),
        ("PT20", None),
        ("PT1D", None),
        ("0", None),
        ("00:00", None),
        ("20 min", None),
        ("-5", None),
        ("1:2:3:4", None),
        (":", None),
        ("", None),
    ] {
        assert_eq!(duration_s(text), want, "{text}");
    }
    let speed = |metres, more: &[(&str, &str)]| ferry_of(more, metres, true).1;
    // 1,200 m in 10 minutes are 2 m/s
    assert_eq!(speed(1_200.0, &[("duration", "00:10")]), 200);
    // without one, or with one that no ferry makes, by the length
    for more in [
        &[][..],
        &[("duration", "1")],
        &[("duration", "soon")],
        &[("duration", "25:00")],
    ] {
        assert_eq!(speed(1_999.0, more), 278);
        assert_eq!(speed(7_999.0, more), 556);
        assert_eq!(speed(8_000.0, more), 833);
    }
    assert_eq!(speed(0.0, &[("duration", "10")]), 278);
}

/// Ten minutes written as ten hours (way 38214575, the river Paracauari in
/// Brazil) do not close a crossing; a long wait is believed, down to 0.4
/// km/h.
#[test]
fn a_duration_slower_than_any_ferry_is_not_believed() {
    let speed = |metres, text| ferry_of(&[("duration", text)], metres, true).1;
    assert_eq!(speed(810.0, "10:00"), 278);
    assert_eq!(speed(14_864.0, "50:00"), 833);
    // metres in an hour: 0.45 km/h are 12.5 cm/s, and 0.4 are 11.1
    assert_eq!(speed(450.0, "01:00"), 13);
    assert_eq!(speed(401.0, "01:00"), 11);
    assert_eq!(speed(399.0, "01:00"), 278);
    assert_eq!(speed(350.0, "01:00"), 278);
    // way 197210180, from Itajai to Navegantes, with its wait
    assert_eq!(speed(304.0, "00:40"), 13);
}

/// The `duration` is that of all of the way: a part of it, where the file
/// ends, is not made in as long.
#[test]
fn a_part_of_a_crossing_does_not_take_all_of_its_duration() {
    let tags = [("route", "ferry"), ("duration", "01:00")];
    assert_eq!(ferry_of(&tags, 12_000.0, true).1, 333);
    assert_eq!(ferry_of(&tags, 3_000.0, false).1, 556);

    let mut ex = jittered_grid(&mut Rng(5), 6, -8.049, -34.949, 0.0009);
    let ferry = |id, nodes| crate::osm::pbf::Way {
        id,
        tags: Tags(tags.map(|(k, v)| (k.to_string(), v.to_string())).to_vec()),
        nodes,
    };
    // from corner to corner, and the same with a node that is not there
    ex.ways.push(ferry(900_000, vec![1, 36]));
    ex.ways.push(ferry(900_001, vec![1, 36, 999_999]));
    ex.ways.push(ferry(900_002, vec![999_999, 1, 36]));
    let how = BuildOptions {
        road_features: true,
        ..BuildOptions::default()
    };
    let net = network_from_extract_as(ex, &how);
    let speed = |way| {
        let k = (0..net.pair_from.len()).find(|&k| net.pair_way[k] == way);
        let (k, metres) = k.map(|k| (k, f64::from(net.pair_length_mm[k]) / 1000.0))?;
        Some((net.edge_speed_cms[2 * k], (metres / 36.0).round() as i16))
    };
    let all = speed(900_000).unwrap();
    assert_eq!(all.0, all.1);
    for part in [900_001, 900_002] {
        assert_eq!(speed(part), Some((278, all.1)), "{part}");
    }
}

#[test]
fn values_that_make_no_sense_are_errors() {
    SurfaceSpeeds::default().check().unwrap();
    let with = |change: fn(&mut SurfaceSpeeds)| {
        let mut speeds = SurfaceSpeeds::default();
        change(&mut speeds);
        let opts = BuildOptions {
            surface_speeds: Some(speeds),
            ..BuildOptions::default()
        };
        // (before the file is looked for)
        let e = crate::build_network("/nowhere/at/all.pbf", &opts);
        e.unwrap_err().to_string()
    };
    assert!(with(|s| s.gravel = 0.0).contains("gravel must be a factor"));
    assert!(with(|s| s.paved = 1.1).contains("paved must be a factor above 0 and up to 1"));
    assert!(with(|s| s.soft = f64::NAN).contains("soft"));
    assert!(with(|s| s.bad = -1.0).contains("bad must be a speed above 0 km/h, got -1"));
    assert!(!with(|s| s.bad = f64::INFINITY).contains("surface_speeds"));
}

/// Two towns of 8 by 8 streets, one whose blocks are `near` and one far
/// from it, all ways with these tags.
fn town(near: f64, tags: &[(&str, &str)]) -> Extract {
    let mut ex = jittered_grid(&mut Rng(11), 8, -8.049, -34.949, near);
    for way in &mut ex.ways {
        let own = tags.iter().map(|(k, v)| (k.to_string(), v.to_string()));
        way.tags = Tags(own.collect());
    }
    ex
}

fn slowed(speeds: Option<SurfaceSpeeds>) -> BuildOptions {
    BuildOptions {
        surface_speeds: speeds,
        ..BuildOptions::default()
    }
}

/// The speed of every street is what the tags and the table say of it, and
/// nothing else of the network changes.
#[test]
fn speeds_are_those_of_the_table() {
    let all = [
        // tags, and what the speed of the class comes to
        (&[("surface", "asphalt")][..], 1118.0),
        (&[("surface", "sett")], 1118.0 * 0.9),
        (&[("surface", "cobblestone")], 1118.0 * 0.7),
        (&[("surface", "compacted")], 1118.0 * 0.8),
        (&[("surface", "gravel")], 1118.0 * 0.65),
        (&[("surface", "dirt")], 1118.0 * 0.55),
        (&[("surface", "mud")], 1118.0 * 0.35),
        // the slowest of several, be it the worst or not
        (&[("surface", "cobblestone;compacted")], 1118.0 * 0.7),
        (&[("surface", "asphalt;gravel")], 1118.0 * 0.65),
        (&[("surface", "sett;moon_dust;asphalt")], 1118.0 * 0.9),
        (
            &[("surface", "asphalt"), ("smoothness", "intermediate")],
            1118.0,
        ),
        (
            &[("surface", "asphalt"), ("smoothness", "very_bad")],
            2000.0 / 3.6,
        ),
        (&[("surface", "mud"), ("smoothness", "bad")], 1118.0 * 0.35),
        (
            &[("surface", "mud"), ("smoothness", "horrible")],
            1000.0 / 3.6,
        ),
        (
            &[("surface", "asphalt"), ("smoothness", "impassable")],
            500.0 / 3.6,
        ),
        (
            &[
                ("surface", "asphalt"),
                ("maxspeed", "20"),
                ("smoothness", "bad"),
            ],
            556.0,
        ),
    ];
    for (tags, want) in all {
        let mut tags = tags.to_vec();
        tags.push(("highway", "residential"));
        let ex = town(0.001, &tags);
        let plain = network_from_extract(ex.clone());
        let mut slow = network_from_extract_as(ex, &slowed(Some(SurfaceSpeeds::default())));
        assert!(slow.features.is_none());
        let speed = f64::round(want) as i16;
        let by_car = |e: &usize| plain.edge_flags[*e] & ALLOWS_CAR != 0;
        for e in (0..plain.n_edges()).filter(by_car) {
            assert_eq!(slow.edge_speed_cms[e], speed, "{tags:?}");
        }
        slow.edge_speed_cms = plain.edge_speed_cms.clone();
        crate::street::saved::same(&slow, &plain).unwrap();
    }
    // a table of one's own
    let speeds = SurfaceSpeeds {
        earth: 0.1,
        ..SurfaceSpeeds::default()
    };
    let ex = town(0.001, &[("highway", "residential"), ("surface", "dirt")]);
    let slow = network_from_extract_as(ex, &slowed(Some(speeds)));
    assert!(slow.edge_speed_cms.iter().all(|&s| s == 112));
    // by which the slowest of several is another
    let speeds = SurfaceSpeeds {
        paved: 0.2,
        ..SurfaceSpeeds::default()
    };
    let several = [("highway", "residential"), ("surface", "paved;mud")];
    let slow = network_from_extract_as(town(0.001, &several), &slowed(Some(speeds)));
    assert!(slow.edge_speed_cms.iter().all(|&s| s == 224));
}

/// Streets without a tag are unpaved by their class and by how many others
/// start in the same cell of 0.01 degrees.
#[test]
fn untagged_streets_are_judged_by_class_and_density() {
    // 112 street segments, in one cell or over many
    let (dense, sparse) = (0.001, 0.01);
    for (class, want) in [
        ("residential", [false, true]),
        ("living_street", [false, true]),
        ("tertiary", [false, true]),
        ("service", [false, true]),
        ("unclassified", [true, true]),
        ("secondary", [false, false]),
        ("primary", [false, false]),
        ("tertiary_link", [false, false]),
    ] {
        for (step, want) in [dense, sparse].into_iter().zip(want) {
            let ex = town(step, &[("highway", class)]);
            let how = BuildOptions {
                road_features: true,
                surface_speeds: Some(SurfaceSpeeds::default()),
                ..BuildOptions::default()
            };
            let plain = network_from_extract(ex.clone());
            let net = network_from_extract_as(ex, &how);
            let features = net.features.as_ref().unwrap();
            let mark = if want { UNPAVED } else { 0 };
            for k in 0..net.pair_from.len() {
                assert_eq!(features.marks(k), mark, "{class}, {step}");
                // what is taken for something is not what is tagged
                assert_eq!(features.surface(k), 0);
                let was = f64::from(plain.edge_speed_cms[2 * k]);
                let slow = if want { (was * 0.65).round() } else { was };
                assert_eq!(f64::from(net.edge_speed_cms[2 * k]), slow);
            }
        }
    }
    // tagged, it is what the tag says, wherever it is
    let ex = town(
        sparse,
        &[("highway", "residential"), ("surface", "asphalt")],
    );
    let how = BuildOptions {
        road_features: true,
        ..BuildOptions::default()
    };
    let net = network_from_extract_as(ex, &how);
    let features = net.features.as_ref().unwrap();
    assert!((0..net.pair_from.len()).all(|k| (features.marks(k), features.surface(k)) == (0, 1)));
    // and with a table of one's own, what that says
    let untagged = UntaggedStreets {
        unpaved_below: vec![("Primary".into(), u32::MAX), ("residential".into(), 0)],
    };
    let how = BuildOptions {
        untagged_streets: untagged,
        ..how
    };
    for (class, mark) in [
        ("primary", UNPAVED),
        ("residential", 0),
        ("unclassified", 0),
    ] {
        let net = network_from_extract_as(town(sparse, &[("highway", class)]), &how);
        let features = net.features.as_ref().unwrap();
        assert!((0..net.pair_from.len()).all(|k| features.marks(k) == mark));
    }
}

/// The count is that of the cell alone: the limit, and one below it.
#[test]
fn the_density_is_that_of_the_cell() {
    let ex = town(0.003, &[("highway", "residential")]);
    let plain = network_from_extract(ex.clone());
    let cell = |k: usize| {
        let v = plain.pair_from[k] as usize;
        [plain.v_lat[v], plain.v_lon[v]].map(|x| (f64::from(x) / 1e5).floor() as i32)
    };
    let n = plain.pair_from.len();
    let count = |k: usize| (0..n).filter(|&j| cell(j) == cell(k)).count();
    let counts: Vec<usize> = (0..n).map(count).collect();
    let limit = counts[n / 2];
    assert!(counts.iter().any(|&c| c < limit) && counts.iter().any(|&c| c > limit));
    let untagged = UntaggedStreets {
        unpaved_below: vec![("residential".into(), limit as u32)],
    };
    let how = BuildOptions {
        road_features: true,
        untagged_streets: untagged,
        ..BuildOptions::default()
    };
    let net = network_from_extract_as(ex, &how);
    let features = net.features.as_ref().unwrap();
    for (k, &count) in counts.iter().enumerate() {
        assert_eq!(features.marks(k) == UNPAVED, count < limit);
    }
}

/// Two towns with a strait between them: a car crosses it with the road
/// features, and nobody without.
#[test]
fn ferries_are_streets_for_cars_alone() {
    let mut ex = jittered_grid(&mut Rng(5), 8, -8.0, -35.0, 0.001);
    let other = jittered_grid(&mut Rng(6), 8, -8.0, -34.9, 0.001);
    let shift = 100_000;
    ex.node_ids
        .extend(other.node_ids.iter().map(|id| id + shift));
    ex.lat.extend(&other.lat);
    ex.lon.extend(&other.lon);
    ex.ref_counts.extend(&other.ref_counts);
    for mut way in other.ways {
        way.id += shift;
        way.nodes.iter_mut().for_each(|n| *n += shift);
        ex.ways.push(way);
    }
    let owned = |kv: &[(&str, &str)]| {
        Tags(
            kv.iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
        )
    };
    let plain = network_from_extract(ex.clone());
    let line = |id, tags| crate::osm::pbf::Way {
        id,
        tags: owned(tags),
        nodes: vec![8, 1 + shift],
    };
    ex.ways.push(line(
        900_000,
        &[("route", "ferry"), ("duration", "00:30"), ("toll", "yes")],
    ));
    ex.ways
        .push(line(900_001, &[("route", "ferry"), ("foot", "yes")]));
    // without the option there is no trace of them
    let without = network_from_extract(ex.clone());
    crate::street::saved::same(&without, &plain).unwrap();
    let how = BuildOptions {
        road_features: true,
        street_names: true,
        ..BuildOptions::default()
    };
    let net = network_from_extract_as(ex, &how);
    assert_eq!(net.envelope, plain.envelope);
    let features = net.features.as_ref().unwrap();
    let crossings: Vec<usize> = (0..net.pair_from.len())
        .filter(|&k| net.pair_way[k] >= 900_000)
        .collect();
    let flags = |k: usize| net.edge_flags[2 * k] & net.edge_flags[2 * k + 1];
    let any = |k: usize| net.edge_flags[2 * k] | net.edge_flags[2 * k + 1];
    for &k in &crossings {
        assert!(net.is_ferry(2 * k));
        assert_eq!(any(k) & (ALLOWS_PEDESTRIAN | ALLOWS_BIKE | LINKABLE), 0);
        if net.pair_way[k] == 900_000 {
            assert_eq!(
                (features.marks(k), flags(k) & ALLOWS_CAR),
                (TOLL | FERRY, ALLOWS_CAR)
            );
            let metres = f64::from(net.pair_length_mm[k]) / 1000.0;
            let seconds = metres / f64::from(net.edge_speed_cms[2 * k]) * 100.0;
            assert!((seconds - 1_800.0).abs() < 3.0, "{seconds} s");
        } else {
            assert_eq!(any(k) & ALLOWS_CAR, 0);
        }
    }
    assert!(crossings.iter().any(|&k| net.pair_way[k] == 900_000));
    assert!((0..net.pair_from.len()).all(|k| crossings.contains(&k) || !net.is_ferry(2 * k)));
    // the index of what is near a place has the streets and no ferry
    let mut found = Vec::new();
    let [xmin, ymin, xmax, ymax] = net.bbox().map(|deg| (deg * 1e7) as i64);
    net.index
        .query(ymin - 9, xmin - 9, ymax + 9, xmax + 9, &mut found);
    found.sort_unstable();
    found.dedup();
    let streets = (0..net.pair_from.len() as u32).filter(|&k| !net.is_ferry(2 * k as usize));
    assert!(found.into_iter().eq(streets));
}
