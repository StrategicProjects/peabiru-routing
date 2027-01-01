//! Maneuvers on streets made by hand, one case each, and what holds of the
//! directions of any trip on many pairs of the São Paulo sample.

mod bearing;
mod ends;
pub(crate) mod osrm;

use super::path::PathStep;
use super::*;
use crate::itinerary::detailed_itineraries_noted;
use crate::itinerary::geom::off_street_s;
use crate::osm::pbf::{Extract, Member, MemberKind, Relation, Tags, Way};
use crate::street::build::network_from_extract_with;
use crate::street::car_hierarchy::CarHierarchy;
use crate::street::link::{
    find_split, find_split_driving, is_one_way, ways_out_of_junction, Split,
};
use crate::street::p2p::Req;

/// A place in metres east and north of (0, 0).
pub(crate) type At = (f64, f64);

/// The tags of a way.
pub(crate) type OwnedTags = Vec<(String, String)>;

/// 1e-7 degrees to a metre near the equator.
const UNIT: f64 = 90.0;

pub(crate) fn fixed(p: At) -> (i32, i32) {
    ((p.1 * UNIT).round() as i32, (p.0 * UNIT).round() as i32)
}

pub(crate) fn degrees(p: At) -> (f64, f64) {
    let (lat, lon) = fixed(p);
    (f64::from(lat) / 1e7, f64::from(lon) / 1e7)
}

/// Streets drawn by hand. Every point of a way is a junction, whether or
/// not another way meets it there, but for those of `bends`.
#[derive(Default)]
pub(crate) struct Town {
    pub(crate) ways: Vec<(OwnedTags, Vec<At>)>,
    /// `restriction`, from way, over the junction, to way.
    pub(crate) restrictions: Vec<(&'static str, usize, At, usize)>,
    /// Points where a way bends and nothing meets it.
    pub(crate) bends: Vec<At>,
}

impl Town {
    /// A way with the tags `key=value|key=value`; returns its number.
    pub(crate) fn way(&mut self, tags: &str, points: &[At]) -> usize {
        let tags = tags
            .split('|')
            .map(|t| t.split_once('=').expect("key=value"))
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        self.ways.push((tags, points.to_vec()));
        self.ways.len()
    }

    /// The network. A piece of it is dropped unless a car can go round 40
    /// junctions of it, so every loose end leads, by a street with no name
    /// and no other way in, to a place kilometres away where such a piece
    /// is.
    pub(crate) fn network(&self, street_names: bool) -> StreetNetwork {
        let mut ways = self.ways.clone();
        let hub = (-7000.0, -9000.0);
        let uses = |p: At| {
            let all = self.ways.iter().flat_map(|w| &w.1);
            all.filter(|&&q| fixed(q) == fixed(p)).count()
        };
        let ends = self.ways.iter().flat_map(|w| [w.1[0], w.1[w.1.len() - 1]]);
        let track = vec![
            ("highway".to_string(), "track".to_string()),
            ("motor_vehicle".to_string(), "yes".to_string()),
        ];
        for end in ends.filter(|&p| uses(p) == 1) {
            ways.push((track.clone(), vec![end, hub]));
        }
        let chain = (0..45).map(|k| (hub.0 - 100.0 * f64::from(k), hub.1));
        ways.push((track, chain.collect()));

        let mut nodes: Vec<(i32, i32)> = Vec::new();
        let mut node = |p: At| -> i64 {
            let p = fixed(p);
            let i = nodes.iter().position(|&q| q == p).unwrap_or_else(|| {
                nodes.push(p);
                nodes.len() - 1
            });
            1 + i as i64
        };
        let relations = self
            .restrictions
            .iter()
            .enumerate()
            .map(|(k, &(kind, from, via, to))| {
                let member = |role: &str, kind, id| Member {
                    kind,
                    id,
                    role: role.into(),
                };
                Relation {
                    id: 900 + k as i64,
                    tags: Tags(vec![
                        ("type".into(), "restriction".into()),
                        ("restriction".into(), kind.into()),
                    ]),
                    members: vec![
                        member("from", MemberKind::Way, from as i64),
                        member("via", MemberKind::Node, node(via)),
                        member("to", MemberKind::Way, to as i64),
                    ],
                }
            })
            .collect();
        let ways: Vec<Way> = ways
            .into_iter()
            .enumerate()
            .map(|(k, (tags, points))| Way {
                id: 1 + k as i64,
                tags: Tags(tags),
                nodes: points.into_iter().map(&mut node).collect(),
            })
            .collect();
        let node_ids: Vec<i64> = (1..=nodes.len() as i64).collect();
        network_from_extract_with(
            Extract {
                ref_counts: nodes
                    .iter()
                    .map(|&p| 2 - u32::from(self.bends.iter().any(|&b| fixed(b) == p)))
                    .collect(),
                member_nodes_present: node_ids.clone(),
                member_ways_present: ways.iter().map(|w| w.id).collect(),
                lat: nodes.iter().map(|p| p.0).collect(),
                lon: nodes.iter().map(|p| p.1).collect(),
                node_ids,
                ways,
                relations,
                node_tags: Vec::new(),
                pois: Vec::new(),
            },
            street_names,
        )
    }

    /// The directions from one place to another.
    fn drive(&self, from: At, to: At) -> Vec<Maneuver> {
        let net = self.network(true);
        let p = DrivingParams::default();
        let mut all = driving_directions(&net, &[degrees(from)], &[degrees(to)], &p).unwrap();
        let rows = all.pop().unwrap();
        assert!(rows.len() >= 2, "no trip");
        assert_adds_up(&net, from, to, &rows);
        rows
    }

    /// The directions of the path along the streets through these junctions,
    /// whatever a search would choose: whole streets, a second each. A point
    /// never meets a one-way street, so no trip starts or ends on one.
    fn follow(&self, through: &[At]) -> Vec<Maneuver> {
        let net = self.network(true);
        let streets = Streets::new(&net).unwrap();
        let vertex = |p: At| {
            // the network keeps a node to within a unit
            let (lat, lon) = fixed(p);
            let at =
                |v: &usize| (net.v_lat[*v] - lat).abs() <= 1 && (net.v_lon[*v] - lon).abs() <= 1;
            (0..net.n_vertices()).find(at).expect("a junction")
        };
        let steps: Vec<PathStep> = through
            .windows(2)
            .map(|w| {
                let (a, b) = (vertex(w[0]), vertex(w[1]));
                let to_b =
                    |e: &&u32| net.edge_to(**e as usize) == b && streets.open_to_cars(**e as usize);
                let edge = *net.out_edges(a).iter().find(to_b).expect("a street");
                PathStep {
                    edge,
                    seconds: 1,
                    mm: net.pair_length_mm[edge as usize / 2],
                }
            })
            .collect();
        let end = |edge: u32, p: At| {
            let k = edge as usize / 2;
            let (fixed_lat, fixed_lon) = fixed(p);
            let at_first = net.pair_from[k] as usize == vertex(p);
            let length = net.pair_length_mm[k];
            Split {
                edge: 2 * k as u32,
                vertex0: net.pair_from[k],
                vertex1: net.pair_to[k],
                distance0_mm: if at_first { 0 } else { length },
                distance1_mm: if at_first { length } else { 0 },
                distance_to_edge_mm: 0,
                // every street is a single straight line
                seg: 0,
                fixed_lat,
                fixed_lon,
            }
        };
        let path = StreetPath {
            origin: end(steps[0].edge, through[0]),
            destination: end(steps[steps.len() - 1].edge, through[through.len() - 1]),
            steps,
        };
        let told = maneuvers(&streets, &path);
        table(&streets, &path, &told, (0, 0), false)
    }

    /// The directions as text, without the two ends: what happens, which way
    /// and which exit, and the street after it.
    fn told(&self, from: At, to: At) -> Vec<String> {
        inner(&self.drive(from, to))
    }
}

/// The rows but the first and the last, as text.
fn inner(rows: &[Maneuver]) -> Vec<String> {
    rows[1..rows.len() - 1].iter().map(text).collect()
}

fn text(m: &Maneuver) -> String {
    let mut s = m.r#type.name().to_string();
    if let Some(w) = m.modifier {
        s += &format!(" {}", w.name());
    }
    if let Some(e) = m.exit {
        s += &format!(" #{e}");
    }
    s + &format!(": {}", m.name.as_deref().unwrap_or("-"))
}

/// Whether a point meets the same place as an end of the directions and as
/// one of an itinerary, which leaves the one-way streets out.
fn meets_the_same(net: &StreetNetwork, (lat, lon): (f64, f64)) -> bool {
    let links = &mut Vec::new();
    find_split(net, lat, lon, Mode::Car, links) == find_split_driving(net, lat, lon, links)
}

/// Whether the trip from a point starts at a junction: the directions leave
/// it by any street, and the itinerary along the one that the point meets.
fn starts_at_a_junction(net: &StreetNetwork, (lat, lon): (f64, f64)) -> bool {
    let split = find_split_driving(net, lat, lon, &mut Vec::new());
    split.is_some_and(|s| !ways_out_of_junction(net, &s).is_empty())
}

/// Seconds on foot, at the walking speed of `p`, between a point and its
/// street, which meet at `split`.
fn off_the_street(split: &Split, p: &DrivingParams) -> i32 {
    off_street_s(split, Req::new(p.walk_speed, 12.0, 2).walk)
}

/// The durations of the rows, and the seconds between the two points and
/// their streets, are the itinerary's, when both have the same ends; less,
/// if any, from a junction.
fn assert_adds_up(net: &StreetNetwork, from: At, to: At, rows: &[Maneuver]) {
    if ![from, to].iter().all(|&p| meets_the_same(net, degrees(p))) {
        return;
    }
    let p = DrivingParams::default();
    let (o, d) = (degrees(from), degrees(to));
    let (its, _) = detailed_itineraries_noted(net, None, &[o], &[d], &p.itinerary()).unwrap();
    let seconds: i32 = rows.iter().map(|m| m.duration).sum();
    let off = [o, d].map(|(lat, lon)| {
        let split = find_split_driving(net, lat, lon, &mut Vec::new()).unwrap();
        off_the_street(&split, &p)
    });
    let (all, usual) = (seconds + off[0] + off[1], its[0][0].total_duration_s);
    if starts_at_a_junction(net, o) {
        assert!(all <= usual, "{all} s, and the itinerary {usual} s");
    } else {
        assert_eq!(all, usual);
    }
}

const RES: &str = "highway=residential|name=";

/// Rua A from west to east, crossed at (0, 0) by Rua B, a `highway` of this
/// class, from south to north.
fn cross(highway: &str) -> Town {
    let mut t = Town::default();
    t.way(
        "highway=residential|name=Rua A",
        &[(-300.0, 0.0), (0.0, 0.0), (300.0, 0.0)],
    );
    t.way(
        &format!("highway={highway}|name=Rua B"),
        &[(0.0, -300.0), (0.0, 0.0), (0.0, 300.0)],
    );
    t
}

#[test]
fn turns_at_a_crossing() {
    for highway in ["residential", "primary", "service"] {
        let t = cross(highway);
        let west = (-200.0, 0.0);
        assert_eq!(t.told(west, (0.0, 200.0)), ["turn left: Rua B"]);
        assert_eq!(t.told(west, (0.0, -200.0)), ["turn right: Rua B"]);
        // straight over it, whatever the street that crosses
        assert_eq!(t.told(west, (200.0, 0.0)), [""; 0], "{highway}");
    }
}

/// A street left for a lesser one straight ahead is told, when the street
/// itself bends away.
#[test]
fn leaving_the_street_straight_on_is_told() {
    let mut t = Town::default();
    t.way(
        "highway=secondary|name=Avenida",
        &[(-300.0, 0.0), (0.0, 0.0), (150.0, -260.0)],
    );
    t.way(
        &format!("{RES}Travessa"),
        &[(0.0, 0.0), (120.0, 0.0), (190.0, 0.0)],
    );
    let west = (-200.0, 0.0);
    assert_eq!(t.told(west, (100.0, 0.0)), ["turn straight: Travessa"]);
    // and the street followed round its bend, where one could go on
    assert_eq!(t.told(west, (75.0, -130.0)), ["continue right: Avenida"]);
}

#[test]
fn end_of_road() {
    let mut t = Town::default();
    t.way(&format!("{RES}Rua A"), &[(-300.0, 0.0), (0.0, 0.0)]);
    t.way(
        &format!("{RES}Rua B"),
        &[(0.0, -300.0), (0.0, 0.0), (0.0, 300.0)],
    );
    let west = (-200.0, 0.0);
    assert_eq!(t.told(west, (0.0, 200.0)), ["end of road left: Rua B"]);
    assert_eq!(t.told(west, (0.0, -200.0)), ["end of road right: Rua B"]);
    // along the street the other ends at
    assert_eq!(t.told((0.0, -200.0), (0.0, 200.0)), [""; 0]);
    assert_eq!(t.told((0.0, 200.0), west), ["turn right: Rua A"]);
}

#[test]
fn a_bend_with_no_other_way_is_not_told() {
    let mut t = Town::default();
    t.way(
        &format!("{RES}Rua A"),
        &[
            (-300.0, 0.0),
            (0.0, 0.0),
            (0.0, 200.0),
            // and a hairpin
            (10.0, 0.0),
            (10.0, -200.0),
        ],
    );
    assert_eq!(t.told((-200.0, 0.0), (10.0, -100.0)), [""; 0]);
}

/// A way that a car may not take is no other way to go: a path, a one-way
/// street against its direction, a turn that is forbidden. But a turn where
/// other streets meet is told, unless it is slight.
#[test]
fn ways_closed_to_cars_are_no_alternative() {
    let bend = |t: &mut Town| {
        t.way(
            &format!("{RES}Rua A"),
            &[(-300.0, 0.0), (0.0, 0.0), (0.0, 300.0)],
        )
    };
    let (from, to) = ((-200.0, 0.0), (0.0, 200.0));
    let on = [(0.0, 0.0), (300.0, 0.0)];
    let mut t = Town::default();
    bend(&mut t);
    t.way("highway=footway|name=Calçada", &on);
    assert_eq!(t.told(from, to), [""; 0]);

    let mut t = Town::default();
    bend(&mut t);
    let against = [(300.0, 0.0), (0.0, 0.0)];
    t.way(&format!("{RES}Rua B|oneway=yes"), &against);
    assert_eq!(t.told(from, to), ["continue left: Rua A"]);
    // from 35 degrees off straight on, nothing; from 45, a turn
    for (end, told) in [
        ((164.0, 115.0), vec![]),
        ((141.0, 141.0), vec!["continue left: Rua A"]),
    ] {
        let mut t = Town::default();
        t.way(&format!("{RES}Rua A"), &[(-200.0, 0.0), (0.0, 0.0)]);
        t.way(&format!("{RES}Rua A"), &[(0.0, 0.0), end]);
        t.way(&format!("{RES}Rua B|oneway=yes"), &against);
        let way = [(-200.0, 0.0), (0.0, 0.0), end];
        assert_eq!(inner(&t.follow(&way)), told);
    }

    let mut t = Town::default();
    let a = t.way(&format!("{RES}Rua A"), &[(-300.0, 0.0), (0.0, 0.0)]);
    let north = t.way(&format!("{RES}Rua A"), &[(0.0, 0.0), (0.0, 300.0)]);
    let b = t.way(&format!("{RES}Rua B"), &on);
    assert_eq!(t.told(from, to), ["continue left: Rua A"]);
    let rows = t.drive(from, to);
    let open = |rows: &[Maneuver]| rows[1].junction.entry.iter().filter(|&&e| e).count();
    assert_eq!(open(&rows), 2);
    for (kind, onto) in [("no_straight_on", b), ("only_left_turn", north)] {
        t.restrictions = vec![(kind, a, (0.0, 0.0), onto)];
        let rows = t.drive(from, to);
        assert_eq!(inner(&rows), ["continue left: Rua A"]);
        assert_eq!(open(&rows), 1);
    }
}

#[test]
fn forks() {
    let mut t = Town::default();
    t.way(&format!("{RES}Estrada"), &[(-300.0, 0.0), (0.0, 0.0)]);
    t.way(&format!("{RES}Norte"), &[(0.0, 0.0), (300.0, 60.0)]);
    t.way(&format!("{RES}Sul"), &[(0.0, 0.0), (300.0, -60.0)]);
    let west = (-200.0, 0.0);
    assert_eq!(t.told(west, (200.0, 40.0)), ["fork slight left: Norte"]);
    assert_eq!(t.told(west, (200.0, -40.0)), ["fork slight right: Sul"]);

    // straight on and 40 degrees to the right: one way is obvious
    let mut t = Town::default();
    t.way(&format!("{RES}Estrada"), &[(-300.0, 0.0), (0.0, 0.0)]);
    t.way(&format!("{RES}Estrada"), &[(0.0, 0.0), (300.0, 0.0)]);
    t.way(&format!("{RES}Sul"), &[(0.0, 0.0), (230.0, -193.0)]);
    assert_eq!(t.told(west, (200.0, 0.0)), [""; 0]);
    let south = t.told(west, (115.0, -96.5));
    assert_eq!(south, ["turn slight right: Sul"]);

    // the lesser of two ways that are both ahead
    let mut t = Town::default();
    t.way(
        "highway=primary|name=Estrada",
        &[(-300.0, 0.0), (0.0, 0.0), (300.0, 0.0)],
    );
    t.way(&format!("{RES}Sul"), &[(0.0, 0.0), (300.0, -60.0)]);
    assert_eq!(t.told(west, (200.0, 0.0)), [""; 0]);
    let south = t.told(west, (200.0, -40.0));
    assert_eq!(south, ["turn slight right: Sul"]);
}

/// The place at an angle from the east, counterclockwise, and a distance
/// from (0, 0).
fn at(degrees: f64, radius: f64) -> At {
    let a = degrees.to_radians();
    (radius * a.cos(), radius * a.sin())
}

/// The junctions of the ring of [`roundabout`] from one angle to another.
fn ring(from: i32, to: i32) -> Vec<At> {
    let n = (to - from).rem_euclid(360) / 10;
    (0..=n)
        .map(|k| at(f64::from((from + 10 * k + 80).rem_euclid(360) - 80), 30.0))
        .collect()
}

/// A roundabout driven counterclockwise, 30 m in radius. The street from
/// the south comes in and goes out by a lane each; those to the east, the
/// north and the west have one junction each, and a path leaves the ring
/// between the first two.
fn roundabout() -> Town {
    let mut t = Town::default();
    let mut round = ring(-80, 270);
    round.push(round[0]);
    t.way("highway=tertiary|name=Praça|junction=roundabout", &round);
    t.way(
        &format!("{RES}Sul|oneway=yes"),
        &[at(-80.0, 300.0), at(-80.0, 30.0)],
    );
    t.way(
        &format!("{RES}Sul|oneway=yes"),
        &[at(260.0, 30.0), at(260.0, 300.0)],
    );
    for (name, angle) in [("Leste", 0.0), ("Norte", 90.0), ("Oeste", 180.0)] {
        t.way(
            &format!("{RES}{name}"),
            &[at(angle, 30.0), at(angle, 300.0)],
        );
    }
    let path = [at(40.0, 30.0), at(40.0, 90.0)];
    t.way("highway=footway|name=Jardim", &path);
    t
}

#[test]
fn every_exit_of_a_roundabout() {
    let t = roundabout();
    for (exit, name, angle) in [
        (1, "Leste", 0),
        (2, "Norte", 90),
        (3, "Oeste", 180),
        (4, "Sul", 260),
    ] {
        let mut way = vec![at(-80.0, 300.0)];
        way.extend(ring(-80, angle));
        way.push(at(f64::from(angle), 300.0));
        let rows = t.follow(&way);
        let told: Vec<String> = rows.iter().map(text).collect();
        assert_eq!(
            told,
            [
                "depart: Sul".to_string(),
                format!("roundabout right #{exit}: {name}"),
                format!("exit roundabout right: {name}"),
                format!("arrive: {name}"),
            ]
        );
        // the ring is driven between the two
        let part = f64::from(angle + 80) / 360.0;
        let metres = 2.0 * std::f64::consts::PI * 30.0 * part;
        assert!((f64::from(rows[1].distance) - metres).abs() < 2.0);
    }
    // routed, between streets with two directions
    let told = t.told((200.0, 0.0), (0.0, 200.0));
    assert_eq!(
        told,
        ["roundabout right #1: Norte", "exit roundabout right: Norte"]
    );
}

#[test]
fn service_ways_are_exits_only_when_taken() {
    let mut t = roundabout();
    for angle in [50.0, 120.0] {
        t.way("highway=service", &[at(angle, 30.0), at(angle, 300.0)]);
    }
    // one that leaves at the junction of a street changes nothing
    t.way("highway=service", &[at(90.0, 30.0), at(80.0, 300.0)]);
    let mut told = |angle: i32| {
        let mut way = vec![at(-80.0, 300.0)];
        way.extend(ring(-80, angle));
        way.push(at(f64::from(angle), 300.0));
        t.follow(&way)[1].exit
    };
    // Leste, a driveway, Norte, another driveway, Oeste and Sul
    let exits = [0, 50, 90, 120, 180, 260].map(&mut told);
    assert_eq!(exits, [1, 2, 2, 3, 3, 4].map(Some));
}

#[test]
fn a_path_that_starts_or_ends_on_a_roundabout() {
    let t = roundabout();
    let mut way = ring(50, 180);
    way.push((-300.0, 0.0));
    let rows = t.follow(&way);
    let told: Vec<String> = rows.iter().map(text).collect();
    assert_eq!(
        told,
        [
            "depart: Praça",
            "exit roundabout right: Oeste",
            "arrive: Oeste"
        ]
    );
    let mut way = vec![(300.0, 0.0)];
    way.extend(ring(0, 50));
    assert_eq!(inner(&t.follow(&way)), ["roundabout right: Praça"]);
}

/// A motorway to the east with a ramp off to a street below it, that goes
/// north by a bridge, and a ramp from the street back onto the motorway.
fn motorway() -> Town {
    let mut t = Town::default();
    t.way(
        "highway=motorway|name=Rodovia|ref=BR-101",
        &[(-900.0, 0.0), (0.0, 0.0), (1000.0, 0.0), (1900.0, 0.0)],
    );
    t.way(
        "highway=motorway_link|destination=Centro|junction:ref=12|oneway=yes",
        &[(0.0, 0.0), (150.0, -30.0), (450.0, -100.0)],
    );
    t.way(
        "highway=secondary|name=Avenida",
        &[(450.0, -500.0), (450.0, -100.0), (450.0, 400.0)],
    );
    t.way(
        "highway=motorway_link|destination=Recife|oneway=yes",
        &[(450.0, -100.0), (850.0, -30.0), (1000.0, 0.0)],
    );
    t
}

#[test]
fn motorway_ramps() {
    let t = motorway();
    let (west, off, on, east) = ((-900.0, 0.0), (0.0, 0.0), (1000.0, 0.0), (1900.0, 0.0));
    let (lane, below, back) = ((150.0, -30.0), (450.0, -100.0), (850.0, -30.0));
    let rows = t.follow(&[west, off, lane, below, (450.0, 400.0)]);
    let told: Vec<String> = rows.iter().map(text).collect();
    assert_eq!(
        told,
        [
            "depart: Rodovia",
            "off ramp slight right: -",
            "turn left: Avenida",
            "arrive: Avenida"
        ]
    );
    let ramp = &rows[1];
    assert_eq!(ramp.destination.as_deref(), Some("Centro"));
    assert_eq!(ramp.junction_ref.as_deref(), Some("12"));
    assert_eq!(rows[0].r#ref.as_deref(), Some("BR-101"));

    let rows = t.follow(&[(450.0, -500.0), below, back, on, east]);
    assert_eq!(
        inner(&rows),
        ["on ramp right: -", "merge slight left: Rodovia"]
    );
    assert_eq!(rows[1].destination.as_deref(), Some("Recife"));

    // off the motorway, over the street and on again
    let told = inner(&t.follow(&[west, off, lane, below, back, on, east]));
    assert_eq!(
        told,
        ["off ramp slight right: -", "merge slight left: Rodovia"]
    );
    // along it, past both ramps
    assert_eq!(inner(&t.follow(&[west, off, on, east])), [""; 0]);
}

/// A ramp that comes in by the left of the road; one that becomes the road,
/// with no other to join; and one that ends at a trunk road as a street.
#[test]
fn where_a_ramp_ends() {
    let mut t = Town::default();
    let trunk = "highway=trunk|name=Via|oneway=yes";
    t.way(trunk, &[(-300.0, 0.0), (0.0, 0.0), (300.0, 0.0)]);
    let link = "highway=trunk_link|oneway=yes";
    let ramp = t.way(link, &[(-300.0, 80.0), (0.0, 0.0)]);
    let way = [(-300.0, 80.0), (0.0, 0.0), (300.0, 0.0)];
    assert_eq!(inner(&t.follow(&way)), ["merge slight right: Via"]);
    t.ways[ramp - 1].1 = vec![(0.0, 300.0), (0.0, 0.0)];
    let way = [(0.0, 300.0), (0.0, 0.0), (300.0, 0.0)];
    assert_eq!(inner(&t.follow(&way)), ["turn left: Via"]);

    let mut t = Town::default();
    t.way(trunk, &[(0.0, 0.0), (300.0, 0.0)]);
    t.way(link, &[(-300.0, 80.0), (0.0, 0.0)]);
    let way = [(-300.0, 80.0), (0.0, 0.0), (300.0, 0.0)];
    assert_eq!(inner(&t.follow(&way)), ["new name straight: Via"]);
}

/// The slip lanes of streets that are no motorway nor trunk road are streets
/// to turn onto, not ramps.
#[test]
fn the_links_of_lesser_roads_are_streets() {
    for (class, ramp) in [("trunk", true), ("primary", false), ("tertiary", false)] {
        let mut t = Town::default();
        let road = format!("highway={class}|name=Via");
        t.way(&road, &[(-300.0, 0.0), (0.0, 0.0), (300.0, 0.0)]);
        let link = format!("highway={class}_link|oneway=yes");
        let end = (200.0, -170.0);
        t.way(&link, &[(0.0, 0.0), end]);
        t.way(&format!("{RES}Rua"), &[(200.0, -400.0), end, (200.0, 0.0)]);
        t.way(&link, &[end, (400.0, -170.0)]);
        let west = (-300.0, 0.0);
        let told = inner(&t.follow(&[west, (0.0, 0.0), end, (400.0, -170.0)]));
        let first = if ramp {
            "off ramp slight right: -"
        } else {
            "turn slight right: -"
        };
        assert_eq!(told[0], first, "{class}");
        let told = inner(&t.follow(&[(200.0, -400.0), end, (400.0, -170.0)]));
        let kind = if ramp { "on ramp" } else { "turn" };
        assert_eq!(told, [format!("{kind} right: -")], "{class}");
    }
}

/// Going on along a street is nothing to say where another way leaves it
/// beside: a ramp, whatever its class, or a street of the same class that is
/// not the straighter of the two.
#[test]
fn staying_on_the_street_is_the_obvious_way() {
    let (west, o) = ((-300.0, 0.0), (0.0, 0.0));
    let split = |side: &str, on: At, off: At| {
        let mut t = Town::default();
        let road = "highway=trunk|name=Anel|ref=101|oneway=yes";
        t.way(road, &[west, o]);
        t.way(road, &[o, on]);
        t.way(&format!("highway={side}|oneway=yes"), &[o, off]);
        [on, off].map(|to| inner(&t.follow(&[west, o, to])))
    };
    let (straight, bent) = ((300.0, 0.0), (300.0, -60.0));
    // the ramp of a motorway, a class above the road it leaves
    let [on, off] = split("motorway_link", straight, bent);
    assert_eq!((on, off), (vec![], vec!["off ramp slight right: -".into()]));
    // even one that goes on straighter than the road
    let [on, off] = split("motorway_link", bent, straight);
    assert_eq!(on, [""; 0]);
    assert_eq!(off, ["off ramp slight left: -"]);
    // another road of the same class
    let [on, off] = split("trunk|name=Via", straight, bent);
    assert_eq!((on, off), (vec![], vec!["turn slight right: Via".into()]));
    let [on, off] = split("trunk|name=Via", bent, straight);
    assert_eq!(on, ["fork slight right: Anel"]);
    assert_eq!(off, ["fork slight left: Via"]);
    // one of a higher class
    let [on, _] = split("motorway|name=Via", straight, bent);
    assert_eq!(on, ["continue slight left: Anel"]);
}

/// A road that is no ramp ends in another, which goes on.
#[test]
fn two_roads_that_become_one() {
    let (o, east) = ((0.0, 0.0), (300.0, 0.0));
    let joins = |class: &str, name: &str, other: &str, from: At| {
        let mut t = Town::default();
        let road = |name: &str| format!("highway={class}|name={name}|oneway=yes");
        t.way(&road("Anel"), &[(-300.0, 0.0), o]);
        t.way(&road(other), &[o, east]);
        t.way(&road(name), &[from, o]);
        inner(&t.follow(&[from, o, east]))
    };
    let (right, left) = ((-300.0, -80.0), (-300.0, 80.0));
    let told = joins("trunk", "Via", "Anel", right);
    assert_eq!(told, ["merge slight left: Anel"]);
    let told = joins("motorway", "Via", "Anel", left);
    assert_eq!(told, ["merge slight right: Anel"]);
    // the two parts of one road, a road that ends there with the car's, and
    // streets
    assert_eq!(joins("trunk", "Anel", "Anel", right), [""; 0]);
    let told = joins("trunk", "Via", "Outra", right);
    assert_eq!(told, ["new name straight: Outra"]);
    let told = joins("primary", "Via", "Anel", right);
    assert_eq!(told, ["new name straight: Anel"]);
}

/// A ramp that splits in two, and one with a street out of its side.
#[test]
fn a_ramp_that_splits() {
    let mut t = Town::default();
    let link = "highway=motorway_link|oneway=yes|destination=";
    t.way(&format!("{link}Todos"), &[(-300.0, 0.0), (0.0, 0.0)]);
    t.way(&format!("{link}Olinda"), &[(0.0, 0.0), (300.0, 40.0)]);
    let second = t.way(&format!("{link}Recife"), &[(0.0, 0.0), (300.0, -40.0)]);
    let (west, fork) = ((-300.0, 0.0), (0.0, 0.0));
    let rows = t.follow(&[west, fork, (300.0, 40.0)]);
    assert_eq!(text(&rows[1]), "fork slight left: -");
    assert_eq!(rows[1].destination.as_deref(), Some("Olinda"));
    let told = inner(&t.follow(&[west, fork, (300.0, -40.0)]));
    assert_eq!(told, ["fork slight right: -"]);

    t.ways[second - 1].1[1] = (0.0, -300.0);
    assert_eq!(
        inner(&t.follow(&[west, fork, (300.0, 40.0)])),
        [""; 0],
        "the other way does not go ahead"
    );
    let told = inner(&t.follow(&[west, fork, (0.0, -300.0)]));
    assert_eq!(told, ["turn right: -"]);
}

/// Back along a street that goes on: at a junction with no other way, and
/// at a crossing.
#[test]
fn a_u_turn_along_the_street() {
    let t = cross("residential");
    let (south, o) = ((0.0, -300.0), (0.0, 0.0));
    let rows = t.follow(&[(-300.0, 0.0), o, south, o, (0.0, 300.0)]);
    assert_eq!(inner(&rows), ["turn right: Rua B", "continue uturn: Rua B"]);
    let back = &rows[2];
    assert_eq!(
        (back.bearing_before, back.bearing_after),
        (Some(180), Some(0))
    );
    assert_eq!(back.junction.from, back.junction.to);
    assert!(back.junction.entry[back.junction.to.unwrap()]);
    let told = inner(&t.follow(&[south, o, south]));
    assert_eq!(told, ["continue uturn: Rua B"]);
}

/// A street of two carriageways 20 m apart, crossed by another.
fn divided() -> Town {
    let mut t = Town::default();
    let lane = "highway=secondary|name=Avenida|oneway=yes";
    t.way(lane, &[(-300.0, 0.0), (0.0, 0.0), (300.0, 0.0)]);
    t.way(lane, &[(300.0, 20.0), (0.0, 20.0), (-300.0, 20.0)]);
    t.way(
        &format!("{RES}Rua C"),
        &[(0.0, -300.0), (0.0, 0.0), (0.0, 20.0), (0.0, 300.0)],
    );
    t
}

#[test]
fn a_u_turn_over_a_divided_road() {
    let t = divided();
    let (o, over) = ((0.0, 0.0), (0.0, 20.0));
    let (west, back) = ((-300.0, 0.0), (-300.0, 20.0));
    let (south, north) = ((0.0, -300.0), (0.0, 300.0));
    let rows = t.follow(&[west, o, over, back]);
    assert_eq!(inner(&rows), ["continue uturn: Avenida"]);
    let turn = &rows[1];
    assert_eq!(
        (turn.bearing_before, turn.bearing_after),
        (Some(90), Some(270))
    );
    assert_eq!((turn.lon, turn.lat), (0.0, 0.0));
    assert_eq!(turn.distance, 320);
    // one turn onto it and off it, and nothing across it
    let told = inner(&t.follow(&[south, o, over, back]));
    assert_eq!(told, ["turn left: Avenida"]);
    let told = inner(&t.follow(&[west, o, over, north]));
    assert_eq!(told, ["turn left: Rua C"]);
    assert_eq!(t.told((0.0, -200.0), (0.0, 200.0)), [""; 0]);
}

/// Two half turns to the same side a few metres apart are one.
#[test]
fn a_turn_in_two_halves() {
    let mut t = Town::default();
    t.way(
        "highway=tertiary|name=Rua A",
        &[(-300.0, 0.0), (0.0, 0.0), (300.0, 0.0)],
    );
    t.way(
        "highway=tertiary|name=Rua B",
        &[(14.0, -300.0), (14.0, -40.0), (14.0, 14.0), (14.0, 300.0)],
    );
    t.way(&format!("{RES}Corte"), &[(0.0, 0.0), (14.0, 14.0)]);
    let told = t.told((-200.0, 0.0), (14.0, 200.0));
    assert_eq!(told, ["turn left: Rua B"]);
}

/// The place `m` metres from `p`, this many degrees to the left of east.
fn beyond(p: At, left: f64, m: f64) -> At {
    let (sin, cos) = left.to_radians().sin_cos();
    (p.0 + m * cos, p.1 + m * sin)
}

/// Two branches of a street 20 metres apart, each 5 degrees to the left and
/// the one on the right of its junction: the car keeps to the right twice,
/// and turns to neither side.
#[test]
fn two_branches_a_few_metres_apart_are_no_u_turn() {
    let mut t = Town::default();
    let (west, first) = ((-300.0, 0.0), (0.0, 0.0));
    let second = beyond(first, 5.0, 20.0);
    let end = beyond(second, 10.0, 300.0);
    t.way(&format!("{RES}Rua A"), &[west, first, second, end]);
    let major = "highway=secondary|name=Avenida";
    t.way(major, &[first, beyond(first, 15.0, 300.0)]);
    t.way(major, &[second, beyond(second, 20.0, 300.0)]);
    let rows = t.follow(&[west, first, second, end]);
    let right = "continue slight right: Rua A";
    assert_eq!(inner(&rows), [right, right]);
    assert_eq!((rows[1].distance, rows[2].distance), (20, 300));
}

/// A car that turns round an island at the end of a street and comes back by
/// its other lane, which meets the first at `apart` degrees: a U-turn while it
/// goes back, and two turns when it has turned far from there.
#[test]
fn two_turns_past_the_way_back() {
    let round = |apart: f64| {
        let mut t = Town::default();
        let (east, west) = ((10.0, 0.0), (-10.0, 0.0));
        let (from, to) = (
            beyond(east, 270.0, 300.0),
            beyond(west, 270.0 + apart, 300.0),
        );
        t.way(&format!("{RES}Rua A|oneway=yes"), &[from, east]);
        t.way(&format!("{RES}Rua A|oneway=yes"), &[west, to]);
        t.way(
            "highway=secondary|name=Avenida",
            &[(300.0, 0.0), east, west, (-300.0, 0.0)],
        );
        inner(&t.follow(&[from, east, west, to]))
    };
    for apart in [0.0, 20.0, 45.0] {
        assert_eq!(round(apart), ["continue uturn: Rua A"], "{apart}");
    }
    for (apart, second) in [(-20.0, "turn left"), (55.0, "turn sharp left")] {
        let told = round(apart);
        let second = format!("{second}: Rua A");
        assert_eq!(told, ["end of road left: Avenida", &second], "{apart}");
    }
}

/// A lane that leaves a street to the right and, after a turn to the right
/// at its end too, has turned the car past the way back: not to the left.
#[test]
fn a_slip_lane_past_the_way_back() {
    let round = |past: f64| {
        let mut t = Town::default();
        let (o, end) = ((0.0, 0.0), (0.0, -45.0));
        let to = beyond(end, 180.0 - past, 300.0);
        let (west, east) = ((-300.0, 0.0), (300.0, 0.0));
        t.way("highway=tertiary|name=Rua A", &[west, o, east]);
        t.way("highway=tertiary_link|oneway=yes", &[o, end]);
        // one way, so that no other goes on from the lane
        t.way(
            "highway=tertiary|name=Rua B|oneway=yes",
            &[beyond(end, -past, 300.0), end, to],
        );
        inner(&t.follow(&[west, o, end, to]))
    };
    assert_eq!(round(-15.0), ["turn sharp right: Rua B"]);
    assert_eq!(round(0.0), ["turn uturn: Rua B"]);
    assert_eq!(round(20.0), ["turn uturn: Rua B"]);
    assert_eq!(round(49.0), ["turn uturn: Rua B"]);
}

/// What a car turns along a street that is one edge, which its two bearings
/// do not say of one that goes round.
#[test]
fn the_bends_of_a_street() {
    let bend = |line: &[At]| {
        let mut t = Town::default();
        t.way(&format!("{RES}Laco"), line);
        t.bends = line[1..line.len() - 1].to_vec();
        let net = t.network(true);
        let streets = Streets::new(&net).unwrap();
        let named = |e: &usize| streets.names(*e).name == Some("Laco");
        let e = (0..net.n_edges()).find(named).unwrap();
        // the edge that goes as the line does
        let start = fixed(line[0]);
        let from = net.edge_from(e);
        let along =
            (net.v_lat[from] - start.0).abs() <= 1 && (net.v_lon[from] - start.1).abs() <= 1;
        let e = if along { e } else { e ^ 1 };
        (streets.bend(e), streets.bend(e ^ 1))
    };
    let near = |got: (i32, i32), want: i32| {
        assert!(
            (got.0 - want).abs() <= 3 && (got.1 + want).abs() <= 3,
            "{got:?}, {want}"
        );
    };
    near(bend(&[(0.0, 0.0), (50.0, 0.0)]), 0);
    near(bend(&[(0.0, 0.0), (50.0, 0.0), (50.0, 50.0)]), -90);
    near(
        bend(&[(0.0, 0.0), (0.0, 50.0), (20.0, 50.0), (20.0, 0.0)]),
        180,
    );
    near(
        bend(&[(0.0, 0.0), (0.0, 50.0), (20.0, 50.0), (10.0, 0.0)]),
        191,
    );
    near(
        bend(&[
            (0.0, 0.0),
            (0.0, 50.0),
            (-20.0, 50.0),
            (-20.0, 20.0),
            (40.0, 20.0),
        ]),
        -270,
    );
    // one shorter than the metres its bearings are taken over
    near(bend(&[(0.0, 0.0), (0.0, 3.0), (4.0, 3.0), (4.0, 0.0)]), 0);
}

/// Rua A from the west and Rua B to the south, with a lane that cuts the
/// corner `cut` metres before it.
fn slip_lane(lane: &str, b: &str, cut: f64) -> Vec<Maneuver> {
    let mut t = Town::default();
    t.way(
        "highway=tertiary|name=Rua A",
        &[(-300.0, 0.0), (-cut, 0.0), (0.0, 0.0), (300.0, 0.0)],
    );
    t.way(
        &format!("highway=tertiary|name=Rua B{b}"),
        &[(0.0, 300.0), (0.0, 0.0), (0.0, -cut), (0.0, -400.0)],
    );
    t.way(lane, &[(-cut, 0.0), (0.0, -cut)]);
    t.follow(&[(-300.0, 0.0), (-cut, 0.0), (0.0, -cut), (0.0, -400.0)])
}

#[test]
fn a_slip_lane_is_one_turn() {
    let link = "highway=tertiary_link|oneway=yes";
    // onto a street with one direction and with two, by a lane tagged as
    // one and by a stretch without a name
    for b in ["|oneway=yes", ""] {
        for lane in [link, "highway=tertiary|oneway=yes"] {
            let rows = slip_lane(lane, b, 30.0);
            assert_eq!(inner(&rows), ["turn right: Rua B"], "{b} {lane}");
            let turn = &rows[1];
            assert_eq!(
                (turn.bearing_before, turn.bearing_after),
                (Some(90), Some(180))
            );
            assert_eq!((turn.lon, turn.lat), (degrees((-30.0, 0.0)).1, 0.0));
        }
    }
    // a longer one is a street of its own
    let told = inner(&slip_lane(link, "|oneway=yes", 50.0));
    assert_eq!(told, ["turn right: -", "turn right: Rua B"]);
}

/// Rua L comes to Rua M from the west and goes on to the east 20 m further
/// north, with the name `east`.
fn staggered(east: &str) -> Town {
    let mut t = Town::default();
    t.way(
        "highway=tertiary|name=Rua M",
        &[(0.0, -300.0), (0.0, 0.0), (0.0, 20.0), (0.0, 300.0)],
    );
    t.way(&format!("{RES}Rua L"), &[(-300.0, 0.0), (0.0, 0.0)]);
    t.way(
        &format!("{RES}{east}"),
        &[(0.0, 20.0), (300.0, 20.0), (400.0, 20.0)],
    );
    t
}

#[test]
fn a_staggered_crossing_goes_straight_on() {
    let west = (-200.0, 0.0);
    assert_eq!(staggered("Rua L").told(west, (350.0, 20.0)), [""; 0]);
    let told = staggered("Rua K").told(west, (350.0, 20.0));
    assert_eq!(told, ["new name right: Rua K"]);
    // each of the two on its own is a turn
    let told = staggered("Rua L").told(west, (0.0, 200.0));
    assert_eq!(told, ["end of road left: Rua M"]);
}

#[test]
fn new_names() {
    let road = |parts: &[(&str, f64)]| {
        let mut t = Town::default();
        let mut x = 0.0;
        for (tags, length) in parts {
            t.way(
                &format!("highway=residential{tags}"),
                &[(x, 0.0), (x + length / 2.0, 0.0), (x + length, 0.0)],
            );
            x += length;
        }
        t.told((100.0, 0.0), (x - 10.0, 0.0))
    };
    let (a, b, c) = ("|name=A", "|name=B", "|name=C");
    assert_eq!(road(&[(a, 300.0), (b, 300.0)]), ["new name straight: B"]);
    // too short to be told, and the street after it
    assert_eq!(road(&[(a, 300.0), (b, 150.0)]), [""; 0]);
    let told = road(&[(a, 300.0), (b, 150.0), (c, 300.0)]);
    assert_eq!(told, ["new name straight: C"]);
    // back to the name the driver knows
    assert_eq!(road(&[(a, 300.0), (b, 150.0), (a, 300.0)]), [""; 0]);
    // nothing to be called by
    assert_eq!(road(&[(a, 300.0), ("", 300.0), (a, 300.0)]), [""; 0]);
    let told = road(&[(a, 300.0), ("", 300.0), (b, 300.0)]);
    assert_eq!(told, ["new name straight: B"]);
    // the number stays, one of several, though the name changes
    let numbered = [
        ("|name=A|ref=PE-15", 300.0),
        ("|name=B|ref=PE-1; PE-15", 300.0),
    ];
    assert_eq!(road(&numbered), [""; 0]);
    let other = [("|name=A|ref=PE-15", 300.0), ("|name=B|ref=PE-1", 300.0)];
    assert_eq!(road(&other), ["new name straight: B"]);
}

#[test]
fn the_two_ends_and_the_columns_of_a_turn() {
    let t = cross("residential");
    let rows = t.drive((-200.0, 0.0), (0.0, 100.0));
    let told: Vec<String> = rows.iter().map(text).collect();
    assert_eq!(told, ["depart: Rua A", "turn left: Rua B", "arrive: Rua B"]);
    let steps: Vec<u32> = rows.iter().map(|m| m.step).collect();
    assert_eq!(steps, [1, 2, 3]);
    // what is driven, not the whole of the two streets
    let metres: Vec<i32> = rows.iter().map(|m| m.distance).collect();
    assert_eq!(metres, [200, 100, 0]);
    assert_eq!(rows[2].duration, 0);
    let bearings: Vec<_> = rows
        .iter()
        .map(|m| (m.bearing_before, m.bearing_after))
        .collect();
    let (east, north) = (Some(90), Some(0));
    assert_eq!(bearings, [(None, east), (east, north), (north, None)]);
    let point = |p: At| {
        let (lat, lon) = degrees(p);
        [lon, lat]
    };
    let (a, o, b) = (point((-200.0, 0.0)), [0.0, 0.0], point((0.0, 100.0)));
    let places: Vec<_> = rows.iter().map(|m| [m.lon, m.lat]).collect();
    assert_eq!(places, [a, o, b]);
    let lines: Vec<_> = rows.iter().map(|m| m.geometry.clone()).collect();
    assert_eq!(lines, [vec![a, o], vec![o, b], vec![b, b]]);
    assert_eq!(
        rows[1].junction,
        ManeuverJunction {
            bearings: vec![0, 90, 180, 270],
            entry: vec![true, true, true, false],
            from: Some(3),
            to: Some(0),
        }
    );
    let end = |bearing, from, to| ManeuverJunction {
        bearings: vec![bearing],
        entry: vec![true],
        from,
        to,
    };
    assert_eq!(rows[0].junction, end(90, None, Some(0)));
    assert_eq!(rows[2].junction, end(180, Some(0), None));
}

#[test]
fn along_one_street_segment() {
    let t = cross("residential");
    for (from, to, bearing) in [(-250.0, -50.0, 90), (-50.0, -250.0, 270)] {
        let rows = t.drive((from, 0.0), (to, 0.0));
        let told: Vec<String> = rows.iter().map(text).collect();
        assert_eq!(told, ["depart: Rua A", "arrive: Rua A"]);
        assert_eq!(rows[0].distance, 200);
        assert_eq!(rows[0].bearing_after, Some(bearing));
        assert_eq!(rows[1].bearing_before, Some(bearing));
    }
}

/// A trip that ends at a junction, or less than a metre round its corner,
/// arrives there: no turn onto a street nothing is driven of.
#[test]
fn a_trip_that_ends_at_a_junction() {
    let t = cross("residential");
    let west = (-200.0, 0.0);
    for north in [0.0, 0.8] {
        let to = (0.0, north);
        let rows = t.drive(west, to);
        let told: Vec<String> = rows.iter().map(text).collect();
        assert_eq!(told, ["depart: Rua A", "arrive: Rua A"], "{north}");
        let end = &rows[1];
        assert_eq!(end.bearing_before, Some(90));
        assert_eq!(
            (end.junction.bearings[0], end.junction.from),
            (270, Some(0))
        );
        // the place is still where the destination meets the street
        assert_eq!((end.lat, end.lon), degrees(to));
        assert_eq!(rows[0].distance, if north > 0.0 { 201 } else { 200 });
        assert_eq!(*rows[0].geometry.last().unwrap(), [end.lon, end.lat]);
    }
    assert_eq!(t.told(west, (0.0, 1.3)), ["turn left: Rua B"]);
}

/// The same at the start: the car departs along the street it drives.
#[test]
fn a_trip_that_starts_at_a_junction() {
    let t = cross("residential");
    let east = (200.0, 0.0);
    for north in [0.0, 0.8] {
        let from = (0.0, north);
        let rows = t.drive(from, east);
        let told: Vec<String> = rows.iter().map(text).collect();
        assert_eq!(told, ["depart: Rua A", "arrive: Rua A"], "{north}");
        let start = &rows[0];
        assert_eq!(start.bearing_after, Some(90));
        assert_eq!(
            (start.junction.bearings[0], start.junction.to),
            (90, Some(0))
        );
        assert_eq!((start.lat, start.lon), degrees(from));
        assert_eq!(start.distance, if north > 0.0 { 201 } else { 200 });
    }
    let told = t.told((0.0, 1.3), east);
    assert_eq!(told, ["turn left: Rua A"]);
    // less than a metre in all, round the corner: the street of the longer
    // part
    for (from, to, street) in [(0.5, 0.3, "Rua B"), (0.3, 0.5, "Rua A")] {
        let rows = t.drive((0.0, from), (to, 0.0));
        let told: Vec<String> = rows.iter().map(text).collect();
        assert_eq!(
            told,
            [format!("depart: {street}"), format!("arrive: {street}")]
        );
    }
}

/// What is between a point and its street is in no distance and in no
/// duration: the maneuvers of two points off their streets are those of the
/// places where they meet them. The itinerary has the seconds of both
/// stretches.
#[test]
fn the_way_to_the_street_is_not_driven() {
    let t = cross("residential");
    let net = t.network(true);
    let (near, far) = (
        [(200.0, 0.0), (0.0, 100.0)],
        [(200.0, 150.0), (80.0, 100.0)],
    );
    let p = DrivingParams::default();
    let rows = |[from, to]: [At; 2], p: &DrivingParams| {
        let rows = driving_directions(&net, &[degrees(from)], &[degrees(to)], p).unwrap();
        rows.into_iter().next().unwrap()
    };
    let door_to_door = |[from, to]: [At; 2]| {
        let (from, to) = ([degrees(from)], [degrees(to)]);
        let (its, _) = detailed_itineraries_noted(&net, None, &from, &to, &p.itinerary()).unwrap();
        its[0][0].total_duration_s
    };
    let seconds = |rows: &[Maneuver]| rows.iter().map(|m| m.duration).sum::<i32>();

    let told = rows(far, &p);
    assert_eq!(told, rows(near, &p));
    let metres: Vec<i32> = told.iter().map(|m| m.distance).collect();
    assert_eq!(metres, [200, 100, 0]);
    assert_eq!(seconds(&told), door_to_door(near));
    // a millimetre or so short of 150 s and 80 s, whole seconds each
    assert_eq!(seconds(&told) + 149 + 79, door_to_door(far));

    // to the same place, nothing is driven
    let still = rows([far[0]; 2], &p);
    let of: Vec<_> = still
        .iter()
        .map(|m| (m.r#type, m.distance, m.duration))
        .collect();
    assert_eq!(
        of,
        [(ManeuverType::Depart, 0, 0), (ManeuverType::Arrive, 0, 0)]
    );
    assert_eq!(door_to_door([far[0]; 2]), 149 + 149);

    // and the limit is of what is driven, whereas that of the itinerary is of
    // the time from point to point
    let p = DrivingParams {
        max_trip_duration: 1,
        ..p.clone()
    };
    let (from, to) = ([degrees(far[0])], [degrees(far[1])]);
    let itinerary = |minutes: i32| {
        let p = DrivingParams {
            max_trip_duration: minutes,
            ..p.clone()
        };
        let p = p.itinerary();
        let (its, _) = detailed_itineraries_noted(&net, None, &from, &to, &p).unwrap();
        its[0].len()
    };
    assert!(seconds(&told) < 60 && (240..300).contains(&door_to_door(far)));
    assert_eq!(rows(far, &p), told);
    assert_eq!([1, 5].map(itinerary), [0, 1]);
}

/// The network, and the same one with the car hierarchy.
fn with_and_without_hierarchy(net: StreetNetwork) -> [StreetNetwork; 2] {
    let mut fast = net.clone();
    let made = CarHierarchy::of(&net, 1, &CancelToken::new(), |_, _| ()).unwrap();
    fast.car_hierarchy = Some(std::sync::Arc::new(made.0));
    [net, fast]
}

/// The limits are of the seconds driven, to the second and the limit
/// included, however far the points are from their streets and however slow
/// the walk: along one street segment, and by others to one with a bend or to
/// a junction, with the hierarchy and without, with a bearing and without.
#[test]
fn the_limits_are_of_what_is_driven() {
    let mut t = Town::default();
    // a street with nothing between its two ends, and one after a junction
    t.way(&format!("{RES}Rua Longa"), &[(0.0, 0.0), (1500.0, 0.0)]);
    let on = [(1500.0, 0.0), (1500.0, 400.0), (1500.0, 2000.0)];
    t.way(&format!("{RES}Rua do Norte"), &on);
    let (side, across) = ((1500.0, 400.0), (1700.0, 400.0));
    t.way(&format!("{RES}Travessa"), &[side, across]);
    let from = (20.0, -280.0);
    // one metre after the other, off the street by 250 m or, at the last
    // one, where the crossing is, by nothing
    let mut to: Vec<At> = (700..900).map(|m| (f64::from(m), 250.0)).collect();
    to.extend((700..1900).map(|m| (1500.0 - 250.0, f64::from(m))));
    to.push(side);
    let d: Vec<_> = to.iter().map(|&p| degrees(p)).collect();
    let o = vec![degrees(from); d.len()];
    let nets = with_and_without_hierarchy(t.network(true));
    for (i, net) in nets.iter().enumerate() {
        for bearing in [None, Some(Bearing::new(90.0))] {
            let rows = |max_trip_duration, max_car_time, walk_speed| {
                let p = DrivingParams {
                    max_trip_duration,
                    max_car_time,
                    walk_speed,
                    bearings: vec![bearing; o.len()],
                    hierarchy_only: i == 1,
                    ..DrivingParams::default()
                };
                driving_directions(net, &o, &d, &p).unwrap()
            };
            let all = rows(600, 600, 3.6);
            let seconds: Vec<i32> = all
                .iter()
                .map(|r| r.iter().map(|m| m.duration).sum())
                .collect();
            assert!(all.iter().all(|r| r.len() >= 2));
            let mut at_the_limit = [0; 2];
            for minutes in 1..=5 {
                let limit = 60 * minutes;
                let kept = rows(minutes, 120, 3.6);
                for (k, (kept, all)) in kept.iter().zip(&all).enumerate() {
                    let s = seconds[k];
                    let want: &[Maneuver] = if s <= limit { all } else { &[] };
                    assert_eq!(kept, want, "{:?}: {s} s, {minutes} min", to[k]);
                    at_the_limit[0] += usize::from(s == limit);
                    at_the_limit[1] += usize::from(s == limit + 1);
                }
                // either limit, and whatever the walk
                assert_eq!(rows(120, minutes, 3.6), kept);
                assert_eq!(rows(minutes, 120, 0.01), kept);
                assert_eq!(rows(minutes, 120, 500.0), kept);
            }
            assert!(at_the_limit.iter().all(|&n| n > 10), "{at_the_limit:?}");
        }
    }
}

/// On the networks of the packages: of many pairs, those kept within a limit
/// are those whose trip without one is driven in as long or less, and their
/// maneuvers are the same. A destination on a one-way street that is not
/// reached in time may be looked for on another street.
#[test]
fn a_limit_keeps_the_trips_driven_within_it() {
    let spo = crate::sample_data::spo().map(String::from);
    for dir in [spo, crate::sample_data::poa()].into_iter().flatten() {
        let build = crate::BuildOptions {
            street_names: true,
            ..Default::default()
        };
        let network = crate::build_from_dir(&dir, &build).unwrap();
        let nets = with_and_without_hierarchy(network.street().clone());
        const N: usize = 1500;
        let points = scattered(&nets[0], 2 * N);
        let (from, to) = points.split_at(N);
        // where the nearest street is, they are off it by up to some 100 m
        let off = |p: f64| p + 4e-4;
        let from: Vec<_> = from.iter().map(|p| (off(p.0), off(p.1))).collect();
        let to: Vec<_> = to.iter().map(|p| (off(p.0), off(p.1))).collect();
        for net in &nets {
            let rows = |minutes: i32| {
                let p = DrivingParams {
                    max_trip_duration: minutes,
                    ..DrivingParams::default()
                };
                driving_directions(net, &from, &to, &p).unwrap()
            };
            let seconds = |rows: &[Maneuver]| rows.iter().map(|m| m.duration).sum::<i32>();
            let all = rows(100_000);
            let (mut gained, mut elsewhere) = (0, 0);
            for minutes in [1, 2, 3, 5, 8, 12] {
                let p = DrivingParams {
                    max_trip_duration: minutes,
                    ..DrivingParams::default()
                };
                let (its, _) =
                    detailed_itineraries_noted(net, None, &from, &to, &p.itinerary()).unwrap();
                for (i, (kept, all)) in rows(minutes).iter().zip(&all).enumerate() {
                    let what = format!("{dir} {i}, {minutes} min");
                    if !all.is_empty() && seconds(all) <= 60 * minutes {
                        assert_eq!(kept, all, "{what}");
                        gained += usize::from(its[i].is_empty());
                    } else if !kept.is_empty() {
                        let split = find_split_driving(net, to[i].0, to[i].1, &mut Vec::new());
                        assert!(is_one_way(net, &split.unwrap()), "{what}");
                        assert!(seconds(kept) <= 60 * minutes, "{what}");
                        let end = |rows: &[Maneuver]| rows.last().map(|m| (m.lat, m.lon));
                        assert_ne!(end(kept), end(all), "{what}");
                        elsewhere += 1;
                    }
                }
            }
            println!("{dir}: {gained} without an itinerary in time, {elsewhere} elsewhere");
            assert!(gained > 100, "{gained}");
        }
    }
}

#[test]
fn what_is_refused_and_what_has_no_rows() {
    let t = cross("residential");
    let (a, b) = (degrees((-200.0, 0.0)), degrees((0.0, 100.0)));
    let p = DrivingParams::default();
    let refused =
        |net: &StreetNetwork, o: &[(f64, f64)], p: &DrivingParams| match driving_directions(
            net,
            o,
            &[b],
            p,
        ) {
            Err(RouteError::Invalid(e)) => e,
            other => panic!("{other:?}"),
        };
    let net = t.network(true);
    assert!(refused(&t.network(false), &[a], &p).contains("street_names"));
    assert!(refused(&net, &[a, a], &p).contains("pair up"));
    let slow = DrivingParams {
        walk_speed: 0.0,
        ..p.clone()
    };
    refused(&net, &[a], &slow);
    let cancelled = DrivingParams {
        cancel: CancelToken::new(),
        ..p.clone()
    };
    cancelled.cancel.cancel();
    let r = driving_directions(&net, &[a], &[b], &cancelled);
    assert!(matches!(r, Err(RouteError::Cancelled)), "{r:?}");
    // a point far from any street, and a missing one
    let far = [(1.0, 1.0), (f64::NAN, 0.0), a];
    let rows = driving_directions(&net, &far, &[b; 3], &p).unwrap();
    let n: Vec<usize> = rows.iter().map(Vec::len).collect();
    assert_eq!(n, [0, 0, 3]);
    assert!(rows[2].iter().all(|m| m.pair == 2));
}

#[test]
fn the_modifier_of_an_angle() {
    use super::classify::by_angle;
    use ManeuverModifier::*;
    for (from, to, right, left) in [
        (0, 20, Straight, Straight),
        (21, 40, SlightRight, SlightLeft),
        (41, 120, Right, Left),
        (121, 170, SharpRight, SharpLeft),
        (171, 180, Uturn, Uturn),
    ] {
        for angle in [from, to] {
            assert_eq!((by_angle(angle), by_angle(-angle)), (right, left));
        }
    }
}

#[test]
fn every_word_is_its_own() {
    let types: std::collections::BTreeSet<_> = ManeuverType::ALL.iter().map(|t| t.name()).collect();
    assert_eq!(types.len(), 12);
    let ways = ManeuverModifier::ALL.iter().map(|t| t.name());
    assert_eq!(ways.collect::<std::collections::BTreeSet<_>>().len(), 8);
}

/// Points spread over a network, the same ones every time.
pub(crate) fn scattered(net: &StreetNetwork, n: usize) -> Vec<(f64, f64)> {
    let [x0, y0, x1, y1] = net.bbox();
    let mut state = 12u64;
    let mut next = || {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (state >> 33) as f64 / (1u64 << 31) as f64
    };
    (0..n)
        .map(|_| {
            let (x, y) = (next(), next());
            (y0 + y * (y1 - y0), x0 + x * (x1 - x0))
        })
        .collect()
}

fn haversine(a: [f64; 2], b: [f64; 2]) -> f64 {
    crate::fastmath_trig::haversine_m(a[1], a[0], b[1], b[0])
}

fn length(line: &[[f64; 2]]) -> f64 {
    line.windows(2).fold(0.0, |m, w| m + haversine(w[0], w[1]))
}

/// The metres of the leg's line before and after the part driven, which is
/// `driven`: a stretch of the leg's points between the two places where the
/// points of the trip meet the streets.
fn not_driven(leg: &[[f64; 2]], driven: &[[f64; 2]]) -> Option<(f64, f64)> {
    if leg == driven {
        return Some((0.0, 0.0));
    }
    let (start, end) = (driven[0], driven[driven.len() - 1]);
    let inner = &driven[1..driven.len() - 1];
    // an end of the part driven may be a point of the leg itself
    (0..=leg.len().checked_sub(inner.len())?)
        .filter(|&k| leg[k..k + inner.len()] == *inner)
        .map(|k| {
            let mut before = leg[..k].to_vec();
            before.push(start);
            let mut after = vec![end];
            after.extend_from_slice(&leg[k + inner.len()..]);
            (length(&before), length(&after))
        })
        .min_by(|a, b| {
            // the leg's length is that of the three parts
            let off = |p: &(f64, f64)| (length(leg) - p.0 - p.1 - length(driven)).abs();
            off(a).total_cmp(&off(b))
        })
}

#[test]
fn any_trip_agrees_with_its_itinerary() {
    if let Some(dir) = crate::sample_data::spo() {
        trips_agree_with_their_itineraries(dir);
    }
}

/// The same on a whole city, whose trips go through roundabouts.
#[test]
fn any_trip_of_a_city_agrees_with_its_itinerary() {
    if let Some(dir) = crate::sample_data::poa() {
        let rings = trips_agree_with_their_itineraries(&dir);
        assert!(rings > 0);
    }
}

/// Many pairs of points of the network of `dir`; returns how many times
/// their trips go into a roundabout.
fn trips_agree_with_their_itineraries(dir: &str) -> usize {
    let build = crate::BuildOptions {
        street_names: true,
        ..Default::default()
    };
    let network = crate::build_from_dir(dir, &build).unwrap();
    let net = network.street();
    let streets = Streets::new(net).unwrap();
    const N: usize = 3000;
    let points = scattered(net, 2 * N);
    let (mut from, mut to) = (points[..N].to_vec(), points[N..].to_vec());
    // and pairs a few metres apart, on the same street segment or almost
    for (k, &(lat, lon)) in points[..500].iter().enumerate() {
        from.push((lat, lon));
        to.push((lat + 1e-6 * k as f64, lon - 1e-6 * k as f64));
    }
    let p = DrivingParams {
        max_trip_duration: 60,
        walk_speed: 4.3,
        ..Default::default()
    };
    let all = driving_directions(net, &from, &to, &p).unwrap();
    let (its, _) = detailed_itineraries_noted(net, None, &from, &to, &p.itinerary()).unwrap();
    let mut scratch = Vec::new();
    let (mut trips, mut along, mut rings, mut still, mut one_way) = (0, 0, 0, 0, 0);
    let mut far = 0;
    let (mut at_junctions, mut sooner, mut sooner_by_30) = (0, 0, 0);
    for (i, (rows, its)) in all.iter().zip(&its).enumerate() {
        // the itinerary, where it has the ends of the drive
        let as_usual = meets_the_same(net, from[i]) && meets_the_same(net, to[i]);
        let junction = starts_at_a_junction(net, from[i]);
        let leg = (as_usual && !junction)
            .then(|| its.first().map(|it| &it.legs[0]))
            .flatten();
        if as_usual {
            assert_eq!(rows.is_empty(), its.is_empty(), "pair {i}");
        }
        if let Some(it) = its.first().filter(|_| as_usual && junction) {
            let off = [from[i], to[i]].map(|(lat, lon)| {
                let split = find_split_driving(net, lat, lon, &mut Vec::new()).unwrap();
                off_the_street(&split, &p)
            });
            let on = rows.iter().map(|m| m.duration).sum::<i32>();
            let most = it.total_duration_s - off[0] - off[1];
            // (a second more where the point is some millimetres along the
            // street that it meets)
            assert!(
                on <= most + 1,
                "pair {i}: {on} s, and the itinerary {most} s"
            );
            at_junctions += 1;
            sooner += usize::from(on < most);
            sooner_by_30 += usize::from(on + 30 < most);
        }
        if rows.is_empty() {
            continue;
        }
        trips += 1;
        one_way += usize::from(!as_usual);
        let kinds: Vec<ManeuverType> = rows.iter().map(|m| m.r#type).collect();
        let n = rows.len();
        assert_eq!(kinds[0], ManeuverType::Depart);
        assert_eq!(kinds[n - 1], ManeuverType::Arrive);
        assert!(!kinds[1..n - 1]
            .iter()
            .any(|k| matches!(k, ManeuverType::Depart | ManeuverType::Arrive)));

        let seconds = rows.iter().map(|m| m.duration).sum::<i32>();
        assert!(rows.iter().all(|m| m.duration >= 0 && m.distance >= 0));

        // the lines joined are the leg's, cut where the points meet the
        // streets, and the metres are the leg's less what is cut off
        let mut driven = vec![rows[0].geometry[0]];
        for (k, m) in rows.iter().enumerate() {
            assert_eq!(*driven.last().unwrap(), [m.lon, m.lat], "pair {i}");
            assert_eq!(m.geometry[0], [m.lon, m.lat]);
            if k + 1 < n {
                driven.extend(&m.geometry[1..]);
            }
        }
        driven.dedup();
        if driven.len() == 1 {
            driven.push(driven[0]);
        }
        if let Some(leg) = leg {
            let (before, after) =
                not_driven(&leg.geometry, &driven).unwrap_or_else(|| panic!("pair {i}: not cut"));
            if before + after == 0.0 {
                along += 1;
            }
            let point = |(lat, lon): (f64, f64)| [lon, lat];
            let off = haversine(point(from[i]), driven[0])
                + haversine(point(to[i]), driven[driven.len() - 1]);
            let whole = length(&leg.geometry);
            // the itinerary's metres are those driven, the parts of its two
            // end segments that are not, and those off the streets
            assert_eq!(
                i64::from(leg.distance),
                java_round(whole + off),
                "pair {i}: the itinerary's own metres"
            );
            // cutting a segment at a place kept to 1e-7 degrees moves it by
            // a few millimetres
            let cut = whole - before - after - length(&driven);
            assert!(cut.abs() < 0.03, "pair {i}: {cut}");
        }
        let sum: i32 = rows.iter().map(|m| m.distance).sum();
        assert_eq!(i64::from(sum), java_round(length(&driven)), "pair {i}");
        // each distance is the length of its line, to the rounding of the
        // metres from the start at its two ends
        for m in rows {
            let line = length(&m.geometry);
            let off = (f64::from(m.distance) - line).abs();
            assert!(off < 1.001, "pair {i}: {m:?}");
        }
        // something is driven after every maneuver but the arrival, 1 m or
        // more after the first and before the last (less the millimetres a
        // cut moves); only a trip that is a departure and an arrival may be
        // shorter, or of no length
        if n > 2 {
            for (k, m) in rows[..n - 1].iter().enumerate() {
                let line = length(&m.geometry);
                let at_end = k == 0 || k + 2 == n;
                assert!(line > if at_end { 0.98 } else { 0.0 }, "pair {i}: {m:?}");
            }
        }
        still += usize::from(length(&driven) == 0.0);

        // where each one is, and that there is something to say there
        let drive = Drive {
            bearing: None,
            search: true,
        };
        let path = car_path(net, &p.itinerary(), from[i], to[i], &mut scratch, drive);
        let (path, _) = path.unwrap().unwrap();
        // every step is one a car may take, those at the two ends too, but
        // for one onto the street of a destination at its junction, along
        // nothing; and the seconds are those told
        let shut = |k: &usize| !streets.open_to_cars(path.edge(*k));
        for k in (0..path.steps.len()).filter(shut) {
            let s = &path.steps[k];
            assert!(k > 0 && k + 1 == path.steps.len() && (s.seconds, s.mm) == (0, 0));
        }
        let on = path.steps.iter().map(|s| s.seconds).sum::<i32>();
        assert_eq!(seconds, on, "pair {i}");
        // with those between the points and the streets they are the leg's
        if let Some(leg) = leg {
            let off = [path.origin, path.destination].map(|s| off_the_street(&s, &p));
            assert_eq!(seconds + off[0] + off[1], leg.duration_s, "pair {i}");
            far += usize::from(off[0] > 0 && off[1] > 0);
        }
        let degrees = |v: usize| [f64::from(net.v_lon[v]) / 1e7, f64::from(net.v_lat[v]) / 1e7];
        let corners: Vec<[f64; 2]> = path.steps[1..]
            .iter()
            .map(|s| degrees(net.edge_from(s.edge as usize)))
            .collect();
        for m in &rows[1..n - 1] {
            assert!(corners.contains(&[m.lon, m.lat]), "pair {i}");
            let j = &m.junction;
            assert!(j.entry[j.to.unwrap()]);
            assert!(j.bearings.windows(2).all(|w| w[0] <= w[1]));
            let others = j.entry.iter().filter(|&&e| e).count() - 1;
            let told_anyway = matches!(
                m.r#type,
                ManeuverType::Roundabout
                    | ManeuverType::ExitRoundabout
                    | ManeuverType::NewName
                    | ManeuverType::Merge
            ) || j.from == j.to;
            // or a turn where other streets meet that a car may not take
            let angle = m.bearing_after.unwrap() - m.bearing_before.unwrap();
            let bent = junction::fold(angle).abs() > thresholds::SLIGHT_MAX;
            let told_anyway = told_anyway || (j.bearings.len() > 2 && bent);
            assert!(others > 0 || told_anyway, "pair {i}: {m:?}");
        }

        // the exits of each roundabout, counted along the path: the
        // junctions of the ring after the entry with a street out of it
        // that is no service way, and the one it is left at
        let mut exits = Vec::new();
        let driven = path.driven(thresholds::AT_END_MM);
        let edges: Vec<usize> = driven.map(|k| path.edge(k)).collect();
        assert_eq!(rows[0].name.as_deref(), streets.names(edges[0]).name);
        let last = streets.names(edges[edges.len() - 1]).name;
        assert_eq!(rows[n - 1].name.as_deref(), last);
        let ring = |e: usize| net.edge_flags[e] & crate::street::flags::ROUNDABOUT != 0;
        for (k, w) in edges.windows(2).enumerate() {
            if ring(w[0]) || !ring(w[1]) {
                continue;
            }
            let left = edges[k + 1..].iter().position(|&e| !ring(e));
            exits.push(left.map(|n| {
                let on_ring = &edges[k + 1..k + 1 + n];
                let is_exit = |e: &&usize| {
                    let out = net.out_edges(net.edge_to(**e));
                    out.iter().map(|&x| x as usize).any(|x| {
                        let service = streets.names(x).highway == Some("service");
                        streets.open_to_cars(x) && !ring(x) && !service
                    })
                };
                on_ring[..n - 1].iter().filter(is_exit).count() as u32 + 1
            }));
        }
        rings += exits.len();
        let told: Vec<Option<u32>> = rows
            .iter()
            .filter(|m| m.r#type == ManeuverType::Roundabout)
            .map(|m| m.exit)
            .collect();
        assert_eq!(told, exits, "pair {i}");
    }
    println!(
        "{trips} trips, {one_way} on one-way streets, {along} along one segment, {still} still, \
         {rings} roundabouts; {at_junctions} from junctions, {sooner} of them sooner than the \
         itinerary and {sooner_by_30} by more than 30 s"
    );
    assert!(at_junctions > 20 && sooner > 0, "{at_junctions} {sooner}");
    assert!(trips > 500 && along > 40, "{trips} {along}");
    assert!(one_way > 100 && far > 100, "{one_way} {far}");

    // the same rows whatever the threads, and without the lines
    let one = DrivingParams {
        n_threads: 1,
        drop_geometry: true,
        ..p
    };
    let mut bare = all;
    for m in bare.iter_mut().flatten() {
        m.geometry.clear();
    }
    assert_eq!(driving_directions(net, &from, &to, &one).unwrap(), bare);
    rings
}
