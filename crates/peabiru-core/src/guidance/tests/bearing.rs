//! Trips that start with the bearing of the car, and the place and the
//! direction a point has on its street, on streets made by hand.

use super::*;
use crate::inspect::{snap_to_street, SnapParams, StreetPosition};
use crate::street::bearing::Taken;
use crate::street::flags::ALLOWS_CAR;
use crate::street::link::find_split;

fn bearing(degrees: f64, tolerance: f64) -> Bearing {
    Bearing { degrees, tolerance }
}

fn snap(net: &StreetNetwork, p: At, b: Option<Bearing>) -> StreetPosition {
    let (lat, lon) = degrees(p);
    let p = SnapParams { bearing: b };
    snap_to_street(net, lon, lat, &p)
        .unwrap()
        .expect("a street")
}

/// The directions with a bearing at the origin.
fn drive(net: &StreetNetwork, from: At, b: Option<Bearing>, to: At) -> Vec<Maneuver> {
    let p = DrivingParams {
        bearings: vec![b],
        ..DrivingParams::default()
    };
    let rows = driving_directions(net, &[degrees(from)], &[degrees(to)], &p).unwrap();
    rows.into_iter().next().unwrap()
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

/// A point on a one-way street meets the nearest street with two ways, as
/// ever, and the bearing is compared with that one.
#[test]
fn a_one_way_street_is_not_met() {
    let mut t = block();
    let (a, b) = ((150.0, 0.0), (150.0, 200.0));
    // the south and the north sides have a junction halfway
    t.ways[0].1.insert(1, a);
    t.ways[1].1.insert(1, b);
    let one = t.way(&format!("{RES}Única|oneway=yes"), &[a, b]);
    let net = t.network(true);
    let on = (150.0, 40.0);
    for b in [None, Some(Bearing::new(0.0)), Some(Bearing::new(180.0))] {
        let at = snap(&net, on, b);
        assert_eq!(at.name.as_deref(), Some("Rua Sul"));
        assert!((at.distance_m - 40.0).abs() < 0.1, "{at:?}");
        assert!(!at.bearing_agrees);
        let to = (20.0, 200.0);
        assert_eq!(drive(&net, on, b, to), drive(&net, on, None, to));
    }
    // were it met: only the direction of the cars counts
    let mut open = net.clone();
    for f in &mut open.edge_flags {
        *f |= ALLOWS_CAR;
    }
    let (lat, lon) = degrees(on);
    let split = find_split(&open, lat, lon, Mode::Car, &mut Vec::new()).unwrap();
    assert_eq!(net.pair_way[split.edge as usize / 2], one as i64);
    let taken = |b| Taken::at(&net, &split, b);
    assert_eq!(taken(None).edge, split.edge);
    let with = taken(Some(Bearing::new(10.0)));
    assert_eq!((with.edge, with.agreed), (split.edge, true));
    let against = Bearing::new(170.0);
    assert_eq!(against.heading(&net, &split), None);
    assert_eq!(taken(Some(against)).edge, split.edge);
    assert!(Bearing::new(170.0).heading(&open, &split) == Some(split.edge + 1));
}

/// Round a ring open both ways, from a place on it, and on one of a single
/// way, which a point does not meet.
#[test]
fn a_roundabout() {
    let mut t = roundabout();
    // the points of the ring between two streets are bends
    let exits = [0, 90, 180, 260, 280];
    let angles = (0..36).map(|k| 10 * k);
    let bends = angles.filter(|a| !exits.contains(a) && *a != 40);
    t.bends = bends.map(|a| ring(a, a)[0]).collect();
    let on = at(135.0, 30.0);
    let one_way = t.network(true);
    let met = snap(&one_way, on, Some(Bearing::new(225.0)));
    assert!(["Norte", "Oeste"].contains(&met.name.as_deref().unwrap()));

    t.ways[0].0.push(("oneway".into(), "no".into()));
    let net = t.network(true);
    let to = at(180.0, 200.0);
    // counterclockwise, the tangent there is to the southwest
    let there = snap(&net, on, Some(Bearing::new(210.0)));
    assert_eq!(there.name.as_deref(), Some("Praça"));
    assert!(there.bearing_agrees && (there.bearing - 225.0).abs() < 6.0);
    let round = |b: f64| drive(&net, on, Some(Bearing::new(b)), to);
    let (short, long) = (round(225.0), round(45.0));
    let arc = |degrees: f64| 2.0 * std::f64::consts::PI * 30.0 * degrees / 360.0 + 170.0;
    assert!((f64::from(metres(&short)) - arc(45.0)).abs() < 3.0);
    assert!((f64::from(metres(&long)) - arc(315.0)).abs() < 3.0);
    assert_eq!(short, drive(&net, on, None, to));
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
    ] {
        assert_eq!(
            error(vec![good, Some(b)]),
            format!("bearings: origin 2: {why}")
        );
        let p = SnapParams { bearing: Some(b) };
        let e = snap_to_street(&net, 0.0, 0.0, &p).unwrap_err();
        assert_eq!(e, RouteError::Invalid(format!("bearing: {why}")));
    }
    for (lon, lat) in [
        (f64::NAN, 0.0),
        (0.0, f64::INFINITY),
        (181.0, 0.0),
        (0.0, -91.0),
    ] {
        let e = snap_to_street(&net, lon, lat, &SnapParams::default()).unwrap_err();
        assert!(e
            .to_string()
            .starts_with("the point is not a place in degrees: lon "));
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
    let a = snap_to_street(&named, lon, lat, &p).unwrap().unwrap();
    let b = snap_to_street(&bare, lon, lat, &p).unwrap().unwrap();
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
