//! Turn restrictions on streets that park-and-rides and transit stops cut
//! ([`Cuts`]): they go on meaning the turns they meant.

use super::build::network_from_extract;
use super::flags::{ALLOWS_CAR, LINK, RESTRICTION_START};
use super::link::tests::Rng;
use super::restrictions::{Restrictions, Rule};
use super::router::{advance_restrictions, start_restrictions, street_seconds};
use super::{Mode, StreetNetwork};
use crate::osm::pbf::{Extract, Member, MemberKind, Relation, Tags, Way};
use crate::TransitLayer;

const N: usize = 7;

fn node(r: usize, c: usize) -> i64 {
    (1 + r * N + c) as i64
}

fn below(rng: &mut Rng, n: usize) -> usize {
    (rng.next() % n as u64) as usize
}

fn tags(of: &[(&str, &str)]) -> Tags {
    Tags(of.iter().map(|&(k, v)| (k.into(), v.into())).collect())
}

fn street(id: i64, kmh: &str, nodes: Vec<i64>) -> Way {
    Way {
        id,
        tags: tags(&[("highway", "primary"), ("maxspeed", kmh)]),
        nodes,
    }
}

/// The relation of a turn from a way onto another by a node or by ways.
fn rule(id: i64, kind: &str, from: i64, via: &[(MemberKind, i64)], to: i64) -> Relation {
    let member = |kind, id, role: &str| Member {
        kind,
        id,
        role: role.into(),
    };
    let mut members = vec![member(MemberKind::Way, from, "from")];
    members.extend(via.iter().map(|&(kind, id)| member(kind, id, "via")));
    members.push(member(MemberKind::Way, to, "to"));
    Relation {
        id,
        tags: tags(&[("type", "restriction"), ("restriction", kind)]),
        members,
    }
}

/// The streets `ways` of a grid of 7 by 7 junctions, 1e-3 degrees apart
/// near the equator, with a park-and-ride beside each of the points
/// `park_rides`.
fn grid(ways: Vec<Way>, relations: Vec<Relation>, park_rides: &[(f64, f64)]) -> Extract {
    let node_ids: Vec<i64> = (1..=(N * N) as i64).collect();
    let at = |i: &i64| ((*i - 1) as usize / N, (*i - 1) as usize % N);
    let mut member_ways_present: Vec<i64> = ways.iter().map(|w| w.id).collect();
    member_ways_present.sort_unstable();
    let fixed = |deg: f64| (deg * 1e7).round() as i32;
    let pois = (1000..).zip(park_rides);
    Extract {
        ref_counts: vec![2; node_ids.len()],
        member_nodes_present: node_ids.clone(),
        member_ways_present,
        lat: node_ids.iter().map(|i| at(i).0 as i32 * 10_000).collect(),
        lon: node_ids.iter().map(|i| at(i).1 as i32 * 10_000).collect(),
        node_ids,
        ways,
        relations,
        node_tags: Vec::new(),
        pois: pois
            .map(|(id, p)| (id, fixed(p.0), fixed(p.1), tags(&[("park_ride", "yes")])))
            .collect(),
    }
}

/// Stops at `at` in `layer`, linked to the streets: the first ones as a
/// feed's are and the others as those that a scenario adds.
fn link(net: &mut StreetNetwork, layer: &mut TransitLayer, at: &[(f64, f64)]) {
    let first = layer.stop_ids.len();
    for (i, &(lat, lon)) in at.iter().enumerate() {
        layer.stop_ids.push(format!("S{}", first + i));
        layer.stop_lat.push(lat);
        layer.stop_lon.push(lon);
        layer.stop_vertex.push(-1);
    }
    if first == 0 {
        layer.link_stops(net);
    } else {
        layer.link_new_stops(net, first).unwrap();
    }
}

/// A town whose streets are ways of one to three blocks with turn
/// restrictions drawn at random: by a node, among them those of turning
/// back, and by one or two ways. Nearly every one starts, ends and goes on
/// along streets of more than one edge.
fn town(rng: &mut Rng, park_rides: &[(f64, f64)]) -> Extract {
    let mut ways: Vec<Way> = Vec::new();
    for line in 0..2 * N {
        let mut at = 0;
        while at + 1 < N {
            let end = (at + 1 + below(rng, 3)).min(N - 1);
            let mut nodes: Vec<i64> = (at..=end)
                .map(|i| match line < N {
                    true => node(line, i),
                    false => node(i, line - N),
                })
                .collect();
            if below(rng, 2) == 0 {
                nodes.reverse();
            }
            let kmh = ["20", "40", "60"][below(rng, 3)];
            ways.push(street(100 + ways.len() as i64, kmh, nodes));
            at = end;
        }
    }
    let ends = |w: &Way| [w.nodes[0], w.nodes[w.nodes.len() - 1]];
    let mut relations = Vec::new();
    for id in 0..90 {
        let by = [0, 0, 1, 2][below(rng, 4)];
        let mut on = below(rng, ways.len());
        let mut at = ends(&ways[on])[below(rng, 2)];
        let (mut along, junction) = (vec![ways[on].id], at);
        while along.len() < by + 2 {
            let back = along.len() == 1 && by == 0 && below(rng, 4) == 0;
            let next: Vec<usize> = (0..ways.len())
                .filter(|&w| (w == on) == back && ends(&ways[w]).contains(&at))
                .collect();
            if next.is_empty() {
                break;
            }
            on = next[below(rng, next.len())];
            let [a, b] = ends(&ways[on]);
            at = if a == at { b } else { a };
            along.push(ways[on].id);
        }
        if along.len() < by + 2 {
            continue;
        }
        let via: Vec<(MemberKind, i64)> = match by {
            0 => vec![(MemberKind::Node, junction)],
            _ => along[1..=by]
                .iter()
                .map(|&w| (MemberKind::Way, w))
                .collect(),
        };
        let kind = ["no_left_turn", "no_u_turn", "only_straight_on"][below(rng, 3)];
        relations.push(rule(id, kind, along[0], &via, along[by + 1]));
    }
    grid(ways, relations, park_rides)
}

/// Points beside the streets, a few metres off them.
fn beside_streets(rng: &mut Rng, n: usize) -> Vec<(f64, f64)> {
    let mut point = || {
        let (line, along) = (below(rng, N) as f64 * 1e-3 + 3e-5, 6e-3 * rng.unit());
        match rng.next() % 2 {
            0 => (line, along),
            _ => (along, line),
        }
    };
    (0..n).map(|_| point()).collect()
}

/// Every restriction goes along edges one after the other, and the lists
/// and the marks made of them are those of these edges.
#[track_caller]
fn check(net: &StreetNetwork) {
    for list in [&net.restrictions, &net.reverse_restrictions] {
        for r in list.iter() {
            for w in r.along().windows(2) {
                let (end, start) = (net.edge_to(w[0] as usize), net.edge_from(w[1] as usize));
                assert_eq!(end, start, "{r:?}");
            }
        }
    }
    assert_eq!(net.restriction_starts[..], net.restrictions.starts());
    for (e, flags) in (0..).zip(&net.edge_flags) {
        let starts = net.restrictions.from_edge.contains(&e);
        assert_eq!(flags & RESTRICTION_START != 0, starts, "edge {e}");
    }
    assert!(net.reverse_restrictions.iter().all(|r| !r.only));
}

/// The edges of `net` that make edge `e` of the same streets before they
/// were cut, found by where they end: the vertices of before are the first
/// ones, and only two edges of a street meet at a cut.
fn parts_of(net: &StreetNetwork, whole: &StreetNetwork, e: usize) -> Vec<u32> {
    let end = whole.pair_to[e / 2];
    let mut k = e / 2;
    let mut parts = vec![e as u32];
    while net.pair_to[k] != end {
        let at = net.pair_to[k] as usize;
        assert!(at >= whole.n_vertices());
        let street =
            |k: usize| net.pair_from[k] as usize == at && net.edge_flags[2 * k] & LINK == 0;
        k = (0..net.pair_from.len()).find(|&k| street(k)).unwrap();
        parts.push((2 * k + e % 2) as u32);
    }
    if e % 2 == 1 {
        parts.reverse();
    }
    parts
}

/// Whether one of `list`, which all forbid a turn, forbids `onto` after the
/// edges `driven`.
fn forbidden(list: &Restrictions, driven: &[u32], onto: u32) -> bool {
    let after = |r: Rule| {
        let before = [&[r.from_edge], r.via_edges].concat();
        r.to_edge == onto && driven.ends_with(&before)
    };
    list.iter().any(after)
}

/// A car driven at random about the streets before the cuts, and over their
/// parts after them, may take the same turns at every junction; and what the
/// restrictions forbid is what those of reverse searches do, turning back at
/// a cut included.
#[test]
fn cuts_change_no_turn() {
    let (mut cuts, mut turns, mut refused, mut by_ways, mut at_cuts) = (0, 0, 0, 0, 0);
    for seed in 1..=40 {
        let mut rng = Rng(seed);
        let park_rides = beside_streets(&mut rng, [0, 0, 5, 20][seed as usize % 4]);
        let mut ways = Rng(seed + 100);
        let whole = network_from_extract(town(&mut ways, &[]));
        let mut ways = Rng(seed + 100);
        let mut net = network_from_extract(town(&mut ways, &park_rides));
        check(&whole);
        check(&net);
        assert!(whole.n_restrictions() > 30, "{}", whole.n_restrictions());
        let mut layer = TransitLayer::default();
        for n in [[0; 2], [20, 20], [100, 0], [5, 60]][seed as usize / 4 % 4] {
            let stops = beside_streets(&mut rng, n);
            link(&mut net, &mut layer, &stops);
            check(&net);
        }
        assert_eq!(net.n_restrictions(), whole.n_restrictions());
        cuts += net.n_vertices() - whole.n_vertices() - layer.stop_ids.len() - park_rides.len();

        let parts: Vec<Vec<u32>> = (0..whole.n_edges())
            .map(|e| parts_of(&net, &whole, e))
            .collect();
        let streets = |net: &StreetNetwork, v: usize| -> Vec<u32> {
            let out = net.out_edges(v).iter().copied();
            out.filter(|&e| net.edge_flags[e as usize] & LINK == 0)
                .collect()
        };
        let mut e = below(&mut rng, whole.n_edges());
        let (mut before, mut after) = (Vec::new(), Vec::new());
        start_restrictions(&whole, &mut before, e as u32);
        start_restrictions(&net, &mut after, parts[e][0]);
        let mut driven = vec![parts[e][0]];
        let mut left = parts[e][1..].to_vec();
        for _ in 0..4_000 {
            // along the parts of the street to its end
            let go = |on: u32, after: &mut Vec<(u32, u32)>, driven: &mut Vec<u32>| {
                *after = advance_restrictions(&net, after, on).expect("on along the street");
                start_restrictions(&net, after, on);
                driven.push(on);
            };
            for &on in &left {
                for out in streets(&net, net.edge_to(driven[driven.len() - 1] as usize)) {
                    let may = advance_restrictions(&net, &after, out).is_some();
                    let no = forbidden(&net.reverse_restrictions, &driven, out);
                    assert_eq!(may, !no, "seed {seed}, {driven:?} onto {out}");
                    at_cuts += usize::from(no);
                }
                go(on, &mut after, &mut driven);
            }
            let mut open = Vec::new();
            for out in streets(&whole, whole.edge_to(e)) {
                let may = advance_restrictions(&whole, &before, out).is_some();
                let first = parts[out as usize][0];
                let still = advance_restrictions(&net, &after, first).is_some();
                let no = forbidden(&net.reverse_restrictions, &driven, first);
                assert_eq!(
                    (still, no),
                    (may, !may),
                    "seed {seed}, {driven:?} onto {out}"
                );
                turns += 1;
                refused += usize::from(!may);
                by_ways += usize::from(!may && before.iter().any(|&(_, at)| at > 1));
                if may {
                    open.push(out);
                }
            }
            if open.is_empty() {
                // (`only_` restrictions of two ways onto a third)
                (before, after) = (Vec::new(), Vec::new());
                e ^= 1;
                driven.clear();
                start_restrictions(&whole, &mut before, e as u32);
                start_restrictions(&net, &mut after, parts[e][0]);
                driven.push(parts[e][0]);
                left = parts[e][1..].to_vec();
                continue;
            }
            e = open[below(&mut rng, open.len())] as usize;
            before = advance_restrictions(&whole, &before, e as u32).unwrap();
            start_restrictions(&whole, &mut before, e as u32);
            go(parts[e][0], &mut after, &mut driven);
            left = parts[e][1..].to_vec();
        }
    }
    eprintln!(
        "{cuts} cuts; {refused} of {turns} turns refused, {by_ways} by ways, {at_cuts} at cuts"
    );
    assert!(cuts > 1_000 && refused > 20_000 && by_ways > 2_000 && at_cuts > 200);
}

/// A street of the grid with its junction in the centre, where the streets
/// across end: ways 1 (west half, drawn eastwards or westwards), 2 (east),
/// 3 (south) and 4 (north) of the centre, and a way per other line.
fn cross(west_reversed: bool) -> Vec<Way> {
    const C: usize = 3;
    let row = |r: usize, c: std::ops::RangeInclusive<usize>| c.map(|c| node(r, c)).collect();
    let col = |c: usize, r: std::ops::RangeInclusive<usize>| r.map(|r| node(r, c)).collect();
    let mut west: Vec<i64> = row(C, 0..=C);
    if west_reversed {
        west.reverse();
    }
    let mut ways = vec![
        street(1, "40", west),
        street(2, "40", row(C, C..=N - 1)),
        street(3, "40", col(C, 0..=C)),
        street(4, "40", col(C, C..=N - 1)),
    ];
    for i in (0..N).filter(|&i| i != C) {
        ways.push(street(10 + i as i64, "40", row(i, 0..=N - 1)));
        ways.push(street(20 + i as i64, "40", col(i, 0..=N - 1)));
    }
    ways
}

/// A car comes to the centre from the west, where a turn is forbidden or is
/// the only one, on streets that are whole or that park-and-rides, transit
/// stops or both cut: the trips that the restriction makes slower are the
/// same, and the others take no more than the seconds that each part of a
/// street is rounded up to.
#[test]
fn a_cut_beside_a_junction_keeps_its_turn_restrictions() {
    type Points<'a> = &'a [(f64, f64)];
    const AT: f64 = 3e-3;
    let from = (AT + 2e-5, 2.1e-3);
    let to = [(1.5e-3, AT + 2e-5), (AT + 2e-5, 4.6e-3)];
    let (west, near) = ((AT + 3e-5, 2.3e-3), (AT + 3e-5, 2.7e-3));
    let south = (2.5e-3, AT + 3e-5);
    let cut_by: [(Points, Points); 6] = [
        (&[west], &[]),
        (&[], &[west]),
        (&[west, south, near], &[]),
        (&[], &[west, south, near]),
        (&[], &[near, south, west]),
        (&[near], &[south, west]),
    ];
    let seconds =
        |ways: &[Way], kind: Option<(&str, i64)>, (park_rides, stops): (Points, Points)| {
            let centre = [(MemberKind::Node, node(3, 3))];
            let relation = kind.map(|(kind, onto)| rule(1, kind, 1, &centre, onto));
            let relations: Vec<Relation> = relation.into_iter().collect();
            let n = relations.len();
            let mut net = network_from_extract(grid(ways.to_vec(), relations, park_rides));
            assert_eq!(net.n_restrictions(), n);
            // a feed's stop, and the others one by one
            let mut layer = TransitLayer::default();
            for &stop in stops {
                link(&mut net, &mut layer, &[stop]);
            }
            check(&net);
            to.map(|to| street_seconds(&net, from, to, Mode::Car).unwrap())
        };
    for ways in [false, true].map(cross) {
        let free = seconds(&ways, None, (&[], &[]));
        let kinds = [
            (("no_right_turn", 3), [true, false]),
            (("only_straight_on", 2), [true, false]),
            (("only_right_turn", 3), [false, true]),
        ];
        for (kind, slower) in kinds {
            let whole = seconds(&ways, Some(kind), (&[], &[]));
            for by in cut_by {
                let (cut, plain) = (seconds(&ways, Some(kind), by), seconds(&ways, None, by));
                let what = format!("{kind:?} {by:?}: {cut:?} {plain:?}, whole {whole:?}");
                for i in 0..2 {
                    assert_eq!(whole[i] > free[i], slower[i], "{what}");
                    assert_eq!(cut[i] > plain[i], slower[i], "{what}");
                    assert!(cut[i] <= whole[i] + 4, "{what}");
                }
            }
        }
    }
}

/// A network for the tests of other modules: a town of [`town`]'s with
/// stops and park-and-rides on its streets, some of which are one way.
pub(crate) fn cut_town(seed: u64) -> StreetNetwork {
    let mut rng = Rng(seed);
    let park_rides = beside_streets(&mut rng, 6);
    let mut net = network_from_extract(town(&mut rng, &park_rides));
    for k in 0..net.pair_from.len() {
        if net.edge_flags[2 * k] & LINK == 0 && below(&mut rng, 8) == 0 {
            net.edge_flags[2 * k + below(&mut rng, 2)] &= !ALLOWS_CAR;
        }
    }
    let stops = beside_streets(&mut rng, 40);
    link(&mut net, &mut TransitLayer::default(), &stops);
    check(&net);
    net
}
