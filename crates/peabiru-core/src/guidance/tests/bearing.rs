//! Trips that start with the bearing of the car, and the place and the
//! direction a point has on its street, on streets made by hand.

use super::*;
use crate::inspect::{snap_to_street, SnapParams, StreetPosition};
use crate::street::car_hierarchy::CarHierarchy;

fn bearing(degrees: f64, tolerance: f64) -> Bearing {
    Bearing {
        tolerance,
        ..Bearing::new(degrees)
    }
}

fn within(degrees: f64, accuracy: f64) -> Bearing {
    Bearing {
        accuracy,
        ..Bearing::new(degrees)
    }
}

fn snap(net: &StreetNetwork, p: At, b: Option<Bearing>) -> StreetPosition {
    let (lat, lon) = degrees(p);
    let p = SnapParams { bearing: b };
    snap_to_street(net, lat, lon, &p)
        .unwrap()
        .expect("a street")
}

/// The directions with a bearing at the origin, those of the search: the car
/// hierarchy has a trip of the same seconds.
fn drive(net: &StreetNetwork, from: At, b: Option<Bearing>, to: At) -> Vec<Maneuver> {
    let p = DrivingParams {
        bearings: vec![b],
        ..DrivingParams::default()
    };
    let told = |net: &StreetNetwork| {
        let rows = driving_directions(net, &[degrees(from)], &[degrees(to)], &p).unwrap();
        rows.into_iter().next().unwrap()
    };
    let rows = told(net);
    let mut fast = net.clone();
    let made = CarHierarchy::of(net, 1, &CancelToken::new(), |_, _| ()).unwrap();
    fast.car_hierarchy = Some(std::sync::Arc::new(made.0));
    assert_eq!(seconds(&told(&fast)), seconds(&rows));
    rows
}

/// The bearings a trip starts and ends by, and the metres driven.
fn ends(rows: &[Maneuver]) -> (i32, i32, i32) {
    let last = &rows[rows.len() - 1];
    let by = |b: Option<i32>| b.unwrap();
    (
        by(rows[0].bearing_after),
        by(last.bearing_before),
        metres(rows),
    )
}

fn seconds(rows: &[Maneuver]) -> i32 {
    rows.iter().map(|m| m.duration).sum()
}

fn metres(rows: &[Maneuver]) -> i32 {
    rows.iter().map(|m| m.distance).sum()
}

/// A block of four streets, 300 m by 200: Rua Sul and Rua Norte from west to
/// east, Rua Oeste and Rua Leste from south to north, and a street out of it
/// at the northeast, without which it would be a piece of nothing.
fn block() -> Town {
    let mut t = Town::default();
    let (sw, se) = ((0.0, 0.0), (300.0, 0.0));
    let (nw, ne) = ((0.0, 200.0), (300.0, 200.0));
    for (name, a, b) in [
        ("Rua Sul", sw, se),
        ("Rua Norte", nw, ne),
        ("Rua Oeste", sw, nw),
        ("Rua Leste", se, ne),
    ] {
        t.way(&format!("{RES}{name}"), &[a, b]);
    }
    t.way(&format!("{RES}Saída"), &[ne, (600.0, 500.0)]);
    t
}

#[test]
fn a_two_way_street_each_way() {
    let net = block().network(true);
    // in the middle of the south side, to the middle of the north side
    let (from, to) = ((120.0, 0.0), (150.0, 200.0));
    // round by the west side, or by the east
    let west = (270, 90, 120 + 200 + 150);
    let east = (90, 270, 180 + 200 + 150);
    let any = drive(&net, from, None, to);
    assert_eq!(ends(&any), west);
    for b in [270.0, 180.5, 359.5, 300.0] {
        let rows = drive(&net, from, Some(Bearing::new(b)), to);
        assert_eq!(rows, any, "{b}");
    }
    for b in [90.0, 0.5, 179.5, 120.0] {
        let rows = drive(&net, from, Some(Bearing::new(b)), to);
        assert_eq!(ends(&rows), east, "{b}");
        assert!(seconds(&rows) > seconds(&any));
    }
    // neither agrees, or both: as without a bearing
    for b in [
        bearing(0.0, 45.0),
        bearing(180.0, 89.0),
        bearing(100.0, 5.0),
        bearing(0.0, 90.0),
        bearing(10.0, 101.0),
        bearing(90.0, 180.0),
    ] {
        assert_eq!(drive(&net, from, Some(b), to), any, "{b:?}");
        assert!(!snap(&net, from, Some(b)).bearing_agrees);
    }
    // a tolerance of nothing, for the bearing itself
    let east_there = snap(&net, from, Some(Bearing::new(80.0)));
    assert!((east_there.bearing - 90.0).abs() < 0.01 && east_there.bearing_agrees);
    let exact = bearing(east_there.bearing, 0.0);
    assert_eq!(ends(&drive(&net, from, Some(exact), to)), east);
}

/// The destination on the same stretch of street, ahead and behind: the
/// car does not go back but at a junction.
#[test]
fn a_destination_on_the_same_street() {
    let net = block().network(true);
    let (from, to) = ((100.0, 0.0), (140.0, 0.0));
    let ahead = drive(&net, from, Some(Bearing::new(90.0)), to);
    assert_eq!(ahead, drive(&net, from, None, to));
    assert_eq!(metres(&ahead), 40);
    let behind = drive(&net, from, Some(Bearing::new(270.0)), to);
    assert_eq!(behind[0].bearing_after, Some(270));
    // to the corner and back, by a U-turn there
    assert_eq!(metres(&behind), 100 + 140);
    assert_eq!(inner(&behind), ["continue uturn: Rua Sul"]);
    // the car is at its destination already, whatever its bearing
    for b in [90.0, 270.0] {
        let rows = drive(&net, from, Some(Bearing::new(b)), from);
        assert_eq!((rows.len(), metres(&rows)), (2, 0));
    }
}

/// At the end of a street the direction out of it starts there and then,
/// and the other goes along the whole street.
#[test]
fn a_street_end() {
    let net = block().network(true);
    // beyond the corner, so that both streets are as near: the first is met
    let (from, to) = ((-20.0, -20.0), (300.0, 100.0));
    let at = snap(&net, from, None);
    let corner = degrees((0.0, 0.0));
    assert!((at.lat - corner.0).abs() < 2e-7 && (at.lon - corner.1).abs() < 2e-7);
    assert_eq!(at.name.as_deref(), Some("Rua Sul"));
    let along = drive(&net, from, Some(Bearing::new(90.0)), to);
    assert_eq!(ends(&along), (90, 0, 400));
    // to the west there is nothing left of the street: the car is at the
    // corner, and turns there
    let out = drive(&net, from, Some(Bearing::new(270.0)), to);
    assert!(seconds(&out) > seconds(&along));
    let north = drive(&net, from, Some(Bearing::new(270.0)), (0.0, 150.0));
    assert_eq!(north[0].bearing_after, Some(0));
    assert_eq!(metres(&north), 150);
}

/// A street that turns back on itself with no junction in between: the
/// bearing is that of the line at the place, not that from end to end.
#[test]
fn a_street_that_curves() {
    let mut t = Town::default();
    // 200 m to the east, 60 to the north and 200 back to the west
    let (a, b) = ((200.0, 0.0), (200.0, 60.0));
    t.way(&format!("{RES}Curva"), &[(0.0, 0.0), a, b, (0.0, 60.0)]);
    t.bends = vec![a, b];
    t.way(&format!("{RES}Rua A"), &[(0.0, 0.0), (0.0, 60.0)]);
    t.way(&format!("{RES}Saída"), &[(0.0, 0.0), (-300.0, 0.0)]);
    let net = t.network(true);
    let degrees_at = |p: At, b: f64| {
        let at = snap(&net, p, Some(Bearing::new(b)));
        assert_eq!((at.name.as_deref(), at.osm_id), (Some("Curva"), 1));
        (at.bearing.round(), at.bearing_agrees, at.edge_id)
    };
    // the direction it is drawn in goes east, north and then west
    let first = degrees_at((100.0, 5.0), 90.0);
    assert_eq!((first.0, first.1), (90.0, true));
    assert_eq!(degrees_at((195.0, 30.0), 10.0), (0.0, true, first.2));
    assert_eq!(degrees_at((100.0, 55.0), 270.0), (270.0, true, first.2));
    assert_eq!(degrees_at((100.0, 5.0), 270.0), (270.0, true, first.2 ^ 1));
    assert_eq!(degrees_at((100.0, 55.0), 90.0), (90.0, true, first.2 ^ 1));
    // at the bends, midway between the two pieces
    assert_eq!(degrees_at((210.0, -10.0), 45.0), (45.0, true, first.2));
    assert_eq!(degrees_at((210.0, 70.0), 315.0), (315.0, true, first.2));
    assert_eq!(degrees_at((210.0, 70.0), 100.0), (135.0, true, first.2 ^ 1));
    // and the trip goes that way round
    let to = (0.0, 30.0);
    let on = drive(&net, (150.0, 60.0), Some(Bearing::new(280.0)), to);
    assert_eq!((on[0].bearing_after, metres(&on)), (Some(270), 180));
    let back = drive(&net, (150.0, 60.0), Some(Bearing::new(100.0)), to);
    assert_eq!((back[0].bearing_after, metres(&back)), (Some(90), 340));
}

/// The block of [`block`] with Rua Única across it, open to the north only:
/// drawn that way or, with `-1`, the other way.
fn one_way_across(oneway: &str) -> Town {
    let mut t = block();
    let (a, b) = ((150.0, 0.0), (150.0, 200.0));
    // the south and the north sides have a junction halfway
    t.ways[0].1.insert(1, a);
    t.ways[1].1.insert(1, b);
    let points = if oneway == "-1" { [b, a] } else { [a, b] };
    t.way(&format!("{RES}Única|oneway={oneway}"), &points);
    t
}

/// From a one-way street the car goes the way of the street, whatever its
/// bearing.
#[test]
fn from_a_one_way_street() {
    for oneway in ["yes", "-1"] {
        let net = one_way_across(oneway).network(true);
        let on = (152.0, 40.0);
        let to = (20.0, 0.0);
        let any = drive(&net, on, None, to);
        // to the north and round by the east side, by right turns, which
        // are quicker than the left ones of the 260 m shorter way
        assert_eq!(ends(&any), (0, 270, 160 + 150 + 200 + 280));
        assert_eq!(any[0].name.as_deref(), Some("Única"));
        for (b, agrees) in [
            (None, false),
            (Some(Bearing::new(0.0)), true),
            (Some(Bearing::new(80.0)), true),
            (Some(Bearing::new(180.0)), false),
            (Some(bearing(30.0, 20.0)), false),
            (Some(bearing(180.0, 180.0)), true),
        ] {
            let at = snap(&net, on, b);
            assert_eq!(at.name.as_deref(), Some("Única"));
            assert!((at.distance_m - 2.0).abs() < 0.1, "{at:?}");
            assert_eq!(
                (at.bearing.round() % 360.0, at.bearing_agrees),
                (0.0, agrees)
            );
            assert_eq!(at.edge_id % 2, u32::from(oneway == "-1"));
            assert_eq!(drive(&net, on, b, to), any, "{b:?}");
        }
        // an itinerary leaves from the nearest street with two ways
        let p = DrivingParams::default().itinerary();
        let (its, _) =
            detailed_itineraries_noted(&net, None, &[degrees(on)], &[degrees(to)], &p).unwrap();
        assert!(its[0][0].total_duration_s != seconds(&any));
    }
}

/// To a one-way street the car comes in by its beginning, and it does not go
/// back along it.
#[test]
fn to_and_along_a_one_way_street() {
    for oneway in ["yes", "-1"] {
        let net = one_way_across(oneway).network(true);
        let on = (149.0, 150.0);
        // from the north side, 20 m from the corner by the wrong end: to
        // the right all the way round to the other
        let round = drive(&net, (130.0, 200.0), None, on);
        assert_eq!(ends(&round), (90, 0, 20 + 150 + 200 + 150 + 150));
        assert_eq!(round[round.len() - 1].name.as_deref(), Some("Única"));
        let straight = drive(&net, (130.0, 0.0), None, on);
        assert_eq!(ends(&straight), (90, 0, 20 + 150));

        // both on it: ahead, straight; behind, round a side
        let (south, north) = ((150.0, 60.0), (150.0, 90.0));
        assert_eq!(ends(&drive(&net, south, None, north)), (0, 0, 30));
        for b in [None, Some(Bearing::new(180.0)), Some(Bearing::new(0.0))] {
            let back = drive(&net, north, b, south);
            assert_eq!(ends(&back), (0, 0, 110 + 150 + 200 + 150 + 60));
            // and nothing at the same place
            let still = drive(&net, south, b, south);
            assert_eq!(ends(&still), (0, 0, 0));
            assert_eq!(still.len(), 2);
        }
    }
}

/// Between one-way streets at both ends, with a turn that is forbidden into
/// the second.
#[test]
fn a_restriction_into_a_one_way_street() {
    let mut t = one_way_across("yes");
    let corner = (150.0, 0.0);
    // Rua Sul in two ways, for a restriction from one side of the corner
    t.ways[0].1.truncate(2);
    t.way(&format!("{RES}Rua Sul"), &[corner, (300.0, 0.0)]);
    let from = (130.0, 0.0);
    let on = (150.0, 150.0);
    let free = drive(&t.network(true), from, None, on);
    assert_eq!(metres(&free), 170);
    // no left turn from Rua Sul: past the corner, and back to turn right
    t.restrictions.push(("no_left_turn", 1, corner, 6));
    let round = drive(&t.network(true), from, None, on);
    assert_eq!(metres(&round), 20 + 150 + 150 + 150, "{round:?}");
    assert_eq!(ends(&round).1, 0);
}

/// Motorways and tunnels are driven, not met, and a ramp is.
#[test]
fn what_a_point_does_not_meet() {
    for (tags, met) in [
        ("highway=motorway|name=Via", false),
        ("highway=primary|name=Via|tunnel=yes|oneway=yes", false),
        ("highway=motorway_link|name=Via", true),
        ("highway=primary|name=Via|oneway=yes", true),
    ] {
        let mut t = block();
        t.way(tags, &[(0.0, 0.0), (300.0, 200.0)]);
        let net = t.network(true);
        let on = snap(&net, (150.0, 100.0), None);
        assert_eq!(on.name.as_deref() == Some("Via"), met, "{tags}: {on:?}");
        assert_eq!(on.distance_m < 1.0, met);
    }
}

/// Round a ring open both ways, from a place on it, and on one of a single
/// way.
#[test]
fn a_roundabout() {
    let mut t = roundabout();
    // the points of the ring between two streets are bends
    let exits = [0, 90, 180, 260, 280];
    let angles = (0..36).map(|k| 10 * k);
    let bends = angles.filter(|a| !exits.contains(a) && *a != 40);
    t.bends = bends.map(|a| ring(a, a)[0]).collect();
    let on = at(135.0, 30.0);
    let to = at(180.0, 200.0);
    let arc = |degrees: f64| 2.0 * std::f64::consts::PI * 30.0 * degrees / 360.0 + 170.0;
    // counterclockwise, the tangent there is to the southwest
    let one_way = t.network(true);
    for (b, agrees) in [(225.0, true), (45.0, false)] {
        // surely there, or against it a street out of the ring would do
        let b = Some(within(b, 1.0));
        let there = snap(&one_way, on, b);
        assert_eq!(there.name.as_deref(), Some("Praça"));
        assert!((there.bearing - 225.0).abs() < 6.0 && there.bearing_agrees == agrees);
        let rows = drive(&one_way, on, b, to);
        assert!((f64::from(metres(&rows)) - arc(45.0)).abs() < 3.0);
    }
    // to a place on the ring just behind, round all of it
    let rows = drive(&one_way, on, None, at(125.0, 30.0));
    assert!(
        (f64::from(metres(&rows)) + 170.0 - arc(350.0)).abs() < 5.0,
        "{rows:?}"
    );

    t.ways[0].0.push(("oneway".into(), "no".into()));
    let net = t.network(true);
    let there = snap(&net, on, Some(Bearing::new(210.0)));
    assert_eq!(there.name.as_deref(), Some("Praça"));
    assert!(there.bearing_agrees && (there.bearing - 225.0).abs() < 6.0);
    let round = |b: f64| drive(&net, on, Some(Bearing::new(b)), to);
    let (short, long) = (round(225.0), round(45.0));
    assert!((f64::from(metres(&short)) - arc(45.0)).abs() < 3.0);
    assert!((f64::from(metres(&long)) - arc(315.0)).abs() < 3.0);
    assert_eq!(short, drive(&net, on, None, to));
}

/// The two carriageways of an avenue, 14 m apart, and a car on one that is
/// placed nearer to the other.
#[test]
fn a_divided_avenue() {
    let mut t = block();
    let line = |y: f64| [(0.0, y), (300.0, y)];
    let east = t.way("highway=primary|name=Leste-Oeste|oneway=yes", &line(100.0)) as i64;
    let [a, b] = line(114.0);
    let west = t.way("highway=primary|name=Leste-Oeste|oneway=yes", &[b, a]) as i64;
    let net = t.network(true);
    let to = (150.0, 0.0);
    let met = |p, b| {
        let at = snap(&net, p, b);
        if let Some(b) = b {
            let rows = drive(&net, p, Some(b), to);
            assert_eq!(rows[0].bearing_after, Some(at.bearing.round() as i32 % 360));
        }
        (at.osm_id, at.bearing_agrees)
    };
    let on = (150.0, 110.0);
    assert_eq!(met(on, None), (west, false));
    assert_eq!(met(on, Some(Bearing::new(270.0))), (west, true));
    for degrees in [90.0, 60.0, 115.0] {
        assert_eq!(met(on, Some(Bearing::new(degrees))), (east, true));
    }
    // 4 m from one and 10 m from the other: as much farther as three times
    // the accuracy, and no more
    assert_eq!(met(on, Some(within(90.0, 2.1))), (east, true));
    assert_eq!(met(on, Some(within(90.0, 1.9))), (west, false));
    // and as much as 100 m, whatever the accuracy
    let north = (150.0, 160.0);
    assert_eq!(met(north, Some(within(90.0, 1000.0))).0, 2);
    assert_eq!(met((150.0, 330.0), Some(within(80.0, 1000.0))).0, 2);
}

/// A motorway 20 m from a street that runs beside it, and a tunnel: a car
/// starts on them when it goes their way, and never ends there.
#[test]
fn a_motorway_beside_a_street() {
    for tags in [
        "highway=motorway|name=Via Expressa|oneway=yes",
        "highway=primary|name=Via Expressa|oneway=yes|tunnel=yes",
        "highway=primary|name=Via Expressa|oneway=yes|covered=yes",
    ] {
        let mut t = block();
        t.way(tags, &[(0.0, -20.0), (300.0, -20.0)]);
        // the ways onto it and off it
        t.way("highway=motorway_link", &[(0.0, 0.0), (0.0, -20.0)]);
        t.way("highway=motorway_link", &[(300.0, -20.0), (300.0, 0.0)]);
        let net = t.network(true);
        let on = (100.0, -19.0);
        let name = |b| snap(&net, on, b).name.unwrap();
        assert_eq!(name(None), "Rua Sul");
        assert_eq!(name(Some(Bearing::new(80.0))), "Via Expressa");
        assert_eq!(name(Some(Bearing::new(270.0))), "Rua Sul");
        assert_eq!(name(Some(bearing(45.0, 20.0))), "Rua Sul");
        let to = (300.0, 100.0);
        let along = drive(&net, on, Some(Bearing::new(90.0)), to);
        assert_eq!(along[0].name.as_deref(), Some("Via Expressa"));
        assert_eq!(metres(&along), 200 + 20 + 100);
        for b in [None, Some(Bearing::new(270.0))] {
            let rows = drive(&net, on, b, to);
            assert_eq!(rows[0].name.as_deref(), Some("Rua Sul"));
        }
        let there = drive(&net, (300.0, 100.0), None, on);
        assert_eq!(there[there.len() - 1].name.as_deref(), Some("Rua Sul"));
    }
}

/// A bridge over a street, with no junction: the bearing says which.
#[test]
fn on_a_bridge_over_a_street() {
    let mut t = block();
    t.way(
        "highway=primary|name=Viaduto|bridge=yes|layer=1",
        &[(150.0, 200.0), (150.0, -200.0)],
    );
    let net = t.network(true);
    for p in [(150.0, 0.0), (153.0, -1.0), (149.0, 4.0)] {
        for (b, name, way) in [
            (0.0, "Viaduto", 0.0),
            (195.0, "Viaduto", 180.0),
            (90.0, "Rua Sul", 90.0),
            (260.0, "Rua Sul", 270.0),
        ] {
            let at = snap(&net, p, Some(Bearing::new(b)));
            assert_eq!(at.name.as_deref(), Some(name), "{p:?} {b}");
            assert!((at.bearing - way).abs() < 0.1 && at.bearing_agrees);
        }
        // neither agrees: the nearest; both, one way or the other: by the
        // distance and the bearing
        let nearest = snap(&net, p, None);
        let neither = snap(&net, p, Some(bearing(45.0, 30.0)));
        assert_eq!(neither.edge_id / 2, nearest.edge_id / 2);
        assert!(!neither.bearing_agrees);
        let both = snap(&net, p, Some(bearing(5.0, 180.0)));
        assert_eq!(both.name.as_deref(), Some("Viaduto"));
        assert!(!both.bearing_agrees);
    }
}

/// A destination on a one-way street that cannot be reached in time: the
/// nearest street with two ways, once, and not a street farther on.
#[test]
fn a_destination_that_cannot_be_reached() {
    let mut t = block();
    // from a place that only the long way round leads to
    let (start, end) = ((150.0, 90.0), (150.0, 0.0));
    t.ways[0].1.insert(1, end);
    t.way(&format!("{RES}Única|oneway=yes"), &[start, end]);
    let mut net = t.network(true);
    let (from, to) = ((20.0, 0.0), (150.0, 20.0));
    let rows = |net: &StreetNetwork, minutes: i32| {
        let p = DrivingParams {
            max_trip_duration: minutes,
            ..DrivingParams::default()
        };
        let rows = driving_directions(net, &[degrees(from)], &[degrees(to)], &p).unwrap();
        rows.into_iter().next().unwrap()
    };
    let (long, short) = (rows(&net, 120), rows(&net, 10));
    let last = |rows: &[Maneuver]| rows[rows.len() - 1].name.clone().unwrap();
    assert_eq!((&last(&long)[..], &last(&short)[..]), ("Única", "Rua Sul"));
    assert!(metres(&long) > 10_000 && metres(&short) == 130, "{short:?}");
    // what is driven, without the 20 m on foot from the street
    assert!((130 / 14..20).contains(&seconds(&short)), "{short:?}");
    let made = CarHierarchy::of(&net, 1, &CancelToken::new(), |_, _| ()).unwrap();
    net.car_hierarchy = Some(std::sync::Arc::new(made.0));
    for (minutes, want) in [(120, &long), (10, &short)] {
        assert_eq!(seconds(&rows(&net, minutes)), seconds(want));
        assert_eq!(last(&rows(&net, minutes)), last(want));
    }
    // and with the hierarchy alone
    let p = DrivingParams {
        max_trip_duration: 10,
        hierarchy_only: true,
        ..DrivingParams::default()
    };
    let alone = driving_directions(&net, &[degrees(from)], &[degrees(to)], &p).unwrap();
    assert_eq!(last(&alone[0]), "Rua Sul");
}

/// A destination at the junction that a one-way street begins or ends at:
/// a car that gets to the junction is there.
#[test]
fn a_destination_at_the_junction_of_a_one_way_street() {
    let corner = (150.0, 0.0);
    for oneway in ["yes", "-1"] {
        // drawn first, so that a point at the junction meets it
        let mut t = Town::default();
        let points = [corner, (150.0, 200.0)];
        t.way(&format!("{RES}Única|oneway={oneway}"), &points);
        let mut round = block();
        round.ways[0].1.insert(1, corner);
        round.ways[1].1.insert(1, (150.0, 200.0));
        t.ways.extend(round.ways);
        t.way(&format!("{RES}Saída Sul"), &[corner, (150.0, -300.0)]);
        // no turn into it from the west, which is not in the way either
        t.restrictions.push(("no_left_turn", 2, corner, 1));
        let net = t.network(true);
        assert_eq!(snap(&net, corner, None).name.as_deref(), Some("Única"));
        for (from, by, far) in [
            ((130.0, 0.0), 90, 20),
            ((200.0, 0.0), 270, 50),
            ((150.0, -80.0), 0, 80),
        ] {
            let rows = drive(&net, from, None, corner);
            assert_eq!(ends(&rows), (by, by, far), "{oneway} {rows:?}");
            assert_eq!(rows.len(), 2);
            // the time of the way there, without a turn
            let speed = 9.0;
            assert!(f64::from(seconds(&rows)) < f64::from(far) / speed * 2.0 + 3.0);
        }
        // from the street itself, the way it goes: past its other end and
        // round, or straight down
        let rows = drive(&net, (150.0, 100.0), None, corner);
        assert_eq!(metres(&rows) == 100, oneway == "-1", "{rows:?}");
    }
}

#[test]
fn bearings_out_of_range_are_errors() {
    let net = block().network(true);
    let points = [degrees((100.0, 0.0)), degrees((150.0, 200.0))];
    let error = |bearings: Vec<Option<Bearing>>| {
        let p = DrivingParams {
            bearings,
            ..DrivingParams::default()
        };
        match driving_directions(&net, &points, &points, &p) {
            Err(RouteError::Invalid(m)) => m,
            other => panic!("{other:?}"),
        }
    };
    let good = Some(Bearing::new(360.0));
    let m = error(vec![good]);
    assert_eq!(
        m,
        "bearings must have one element per origin, or none: 1 bearings, 2 origins"
    );
    for (b, why) in [
        (
            bearing(f64::NAN, 90.0),
            "degrees must be from 0 to 360, clockwise from north, got NaN",
        ),
        (
            bearing(-1.0, 90.0),
            "degrees must be from 0 to 360, clockwise from north, got -1",
        ),
        (
            bearing(360.5, 90.0),
            "degrees must be from 0 to 360, clockwise from north, got 360.5",
        ),
        (
            bearing(0.0, -0.5),
            "tolerance must be from 0 to 180 degrees, got -0.5",
        ),
        (
            bearing(0.0, 181.0),
            "tolerance must be from 0 to 180 degrees, got 181",
        ),
        (
            bearing(0.0, f64::NAN),
            "tolerance must be from 0 to 180 degrees, got NaN",
        ),
        (
            within(0.0, 0.0),
            "accuracy must be more than 0 and at most 1000 metres, got 0",
        ),
        (
            within(0.0, 1000.5),
            "accuracy must be more than 0 and at most 1000 metres, got 1000.5",
        ),
        (
            within(0.0, f64::NAN),
            "accuracy must be more than 0 and at most 1000 metres, got NaN",
        ),
    ] {
        assert_eq!(
            error(vec![good, Some(b)]),
            format!("bearings: origin 2: {why}")
        );
        let p = SnapParams { bearing: Some(b) };
        let e = snap_to_street(&net, 0.0, 0.0, &p).unwrap_err();
        assert_eq!(e, RouteError::Invalid(format!("bearing: {why}")));
    }
    for (lat, lon) in [
        (0.0, f64::NAN),
        (f64::INFINITY, 0.0),
        (0.0, 181.0),
        (-91.0, 0.0),
    ] {
        let e = snap_to_street(&net, lat, lon, &SnapParams::default()).unwrap_err();
        assert!(e
            .to_string()
            .starts_with("the point is not a place in degrees: lat "));
    }
    // none for either, as none at all; and 360 is 0
    let of = |bearings| {
        let p = DrivingParams {
            bearings,
            ..DrivingParams::default()
        };
        driving_directions(&net, &points, &points, &p).unwrap()
    };
    assert_eq!(of(vec![None, None]), of(Vec::new()));
    let north = |x| Some(Bearing::new(x));
    assert_eq!(of(vec![None, north(0.0)]), of(vec![None, north(360.0)]));
}

#[test]
fn a_place_out_of_reach_or_without_names() {
    let t = block();
    let (lat, lon) = degrees((150.0, -5.0));
    let bare = t.network(false);
    let named = t.network(true);
    let p = SnapParams::default();
    let a = snap_to_street(&named, lat, lon, &p).unwrap().unwrap();
    let b = snap_to_street(&bare, lat, lon, &p).unwrap().unwrap();
    assert_eq!(
        (a.name.as_deref(), a.r#ref.as_deref()),
        (Some("Rua Sul"), None)
    );
    assert_eq!((a.osm_id, a.edge_id % 2), (1, 0));
    assert!((a.distance_m - 5.0).abs() < 0.1 && !a.bearing_agrees);
    assert_eq!(b, StreetPosition { name: None, ..a });
    // 2 km from any street
    assert_eq!(snap_to_street(&named, 0.05, 0.05, &p), Ok(None));
}

/// Two places of a one-way street in the far north, met by points at
/// different latitudes, whose metres along the street are of different
/// scales: what counts is where the places are. A car that is already there
/// stays, one some centimetres before drives them, and one that is past it
/// goes round and never back.
#[test]
fn along_a_one_way_street_by_the_places() {
    let units = |deg: f64| deg * 1e7 / UNIT;
    for (oneway, sign) in [("yes", 1.0), ("-1", -1.0)] {
        let (west, east) = ((0.0, units(60.0)), (units(0.05), units(60.0)));
        let mut t = Town::default();
        t.way(&format!("{RES}Única|oneway={oneway}"), &[west, east]);
        // the way round, in pieces for a car to have where to go
        let back = (0..=45).map(|k| units(0.05 * (1.0 - f64::from(k) / 45.0)));
        let back = back.map(|x| (x, units(59.9)));
        t.way(
            &format!("{RES}Volta"),
            &[east]
                .into_iter()
                .chain(back)
                .chain([west])
                .collect::<Vec<_>>(),
        );
        let net = t.network(true);
        let mut fast = net.clone();
        let made = CarHierarchy::of(&net, 1, &CancelToken::new(), |_, _| ()).unwrap();
        fast.car_hierarchy = Some(std::sync::Arc::new(made.0));
        let split = |(lat, lon)| find_split_driving(&net, lat, lon, &mut Vec::new()).unwrap();
        let destination = (60.0, 0.025);
        let to = split(destination);
        for north in [0.0025, 0.01, -0.01] {
            // ten-millionths of a degree past the destination, some 5.6 mm
            for past in [-400, -40, -2, -1, 0, 1, 2, 9, 40, 400] {
                let origin = (60.0 + north, 0.025 + sign * f64::from(past) * 1e-7);
                let what = format!("{oneway}, {north}, {past}");
                let from = split(origin);
                let units = f64::from(from.fixed_lon - to.fixed_lon) * sign;
                assert!((units - f64::from(past)).abs() <= 1.0, "{what}");
                for bearing in [None, Some(Bearing::new(90.0)), Some(Bearing::new(270.0))] {
                    let p = DrivingParams {
                        bearings: vec![bearing],
                        ..DrivingParams::default()
                    };
                    let told = |net: &StreetNetwork| {
                        let rows = driving_directions(net, &[origin], &[destination], &p);
                        rows.unwrap().pop().unwrap()
                    };
                    let rows = told(&net);
                    assert_eq!(seconds(&told(&fast)), seconds(&rows), "{what}");
                    let driven: f64 = rows.iter().map(|m| length(&m.geometry)).sum();
                    if units.abs() <= 1.0 {
                        assert_eq!((rows.len(), driven), (2, 0.0), "{what}");
                    } else if units < 0.0 {
                        assert_eq!(rows.len(), 2, "{what}");
                        let metres = -units * 0.005_56;
                        assert!((driven - metres).abs() < 0.01, "{what}: {driven}");
                    } else {
                        assert!(driven > 20_000.0, "{what}: {driven}");
                    }
                }
            }
        }
    }
}
