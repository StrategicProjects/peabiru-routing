//! The trips that keep off some streets against a reference of its own: the
//! words of [`DrivingParams::avoid`](crate::DrivingParams::avoid) taken one
//! by one, over tables of the seconds between all the places there are on
//! small networks. It shares no code with what it checks but the links of
//! the points and the seconds straight along a street.

use super::*;
use crate::itinerary::geom::off_street_s;
use crate::itinerary::via::ViaOrders;
use crate::itinerary::{direct_way, DirectRoute, DirectWay, Drive, ItineraryParams};
use crate::street::car_hierarchy::check::cost;
use crate::street::car_hierarchy::tests::router;
use crate::street::car_hierarchy::tests::{below, chance, places, random_network, with_marks};
use crate::street::features::{given_up, RoadFeatures, SETS, TOLL, UNPAVED};
use crate::street::flags::LINKABLE;
use crate::street::link::tests::{jittered_grid, Rng};
use crate::street::link::{at_ends, find_split, find_split_driving};
use crate::street::{Mode, RoadFeature};
use crate::CancelToken;

/// Farther than anything is.
const FAR: u64 = u64::MAX / 8;

/// Where a car is: a directed edge, at its end, and the turn restrictions
/// that it is in the middle of, with how many of their streets it has seen.
type State = (u32, Vec<(usize, usize)>);

struct Reference<'a> {
    net: &'a StreetNetwork,
    states: Vec<State>,
    /// By set of marks that no street entered has, the seconds from a state
    /// to another, 0 to itself.
    secs: Vec<Vec<Vec<u64>>>,
    /// By set of marks, whether an edge is in a large part.
    large: Vec<Vec<bool>>,
}

/// The state after going on to `f`, when that is allowed.
fn go_on(net: &StreetNetwork, (e, rules): &State, f: u32) -> Option<State> {
    let flags = |e: u32| net.edge_flags[e as usize];
    if flags(f) & ALLOWS_CAR == 0 || flags(*e) & flags(f) & LINK != 0 {
        return None;
    }
    let mut after = Vec::new();
    for &(r, seen) in rules {
        let rule = net.restrictions.at(r);
        let last = seen == rule.via_edges.len();
        let next = if last {
            rule.to_edge
        } else {
            rule.via_edges[seen]
        };
        match (next == f, rule.only) {
            (false, true) => return None,
            (true, false) if last => return None,
            (true, _) if !last => after.push((r, seen + 1)),
            _ => {}
        }
    }
    Some(entered(net, f, after))
}

fn entered(net: &StreetNetwork, f: u32, mut rules: Vec<(usize, usize)>) -> State {
    for r in 0..net.restrictions.len() {
        if net.restrictions.at(r).from_edge == f {
            rules.retain(|x| x.0 != r);
            rules.push((r, 0));
        }
    }
    rules.sort_unstable();
    (f, rules)
}

fn turn(net: &StreetNetwork, e: u32, f: u32) -> u64 {
    match (net.out_angle(e as usize) - net.in_angle(f as usize)).rem_euclid(360) {
        27..=152 => 30,
        153..=206 => 90,
        207..=332 => 10,
        _ => 0,
    }
}

fn metres_per_second(net: &StreetNetwork, e: u32) -> f64 {
    f64::from((f64::from(net.edge_speed_cms[e as usize]) / 100.0) as f32)
}

/// The edges of the large parts: junctions that reach each other.
fn large_by_hand(net: &StreetNetwork, ban: u8, large: usize) -> Vec<bool> {
    let n = net.n_vertices();
    let left = |e: usize| {
        net.edge_flags[e] & ALLOWS_CAR != 0
            && net.edge_flags[e] & LINK == 0
            && net.marks(e) & ban == 0
    };
    let mut reach = vec![vec![false; n]; n];
    for (v, row) in reach.iter_mut().enumerate() {
        let mut todo = vec![v];
        while let Some(x) = todo.pop() {
            if std::mem::replace(&mut row[x], true) {
                continue;
            }
            let out = (0..net.n_edges()).filter(|&e| left(e) && net.edge_from(e) == x);
            todo.extend(out.map(|e| net.edge_to(e)));
        }
    }
    let together = |a: usize, b: usize| reach[a][b] && reach[b][a];
    let size = |e: usize| {
        let (a, b) = (net.edge_from(e), net.edge_to(e));
        if !left(e) || !together(a, b) {
            return 0;
        }
        let of =
            |&f: &usize| left(f) && together(a, net.edge_from(f)) && together(a, net.edge_to(f));
        (0..net.n_edges()).filter(of).count()
    };
    let sizes: Vec<usize> = (0..net.n_edges()).map(size).collect();
    let most = sizes.iter().max().copied().unwrap_or(0);
    let is_large = |&size: &usize| size > 0 && (size >= large || size == most && most < large);
    sizes.iter().map(is_large).collect()
}

/// What the words say a trip takes: the seconds driven, from where the
/// origin meets its street to where the destination does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Said {
    /// It keeps the ban all the way.
    Kept(u64),
    /// It takes a way out of where a point is, or into it.
    WayOut(u64),
    /// The points are as near as their ways out.
    Near(u64),
    None,
}

impl Said {
    fn secs(self) -> Option<u64> {
        match self {
            Said::Kept(s) | Said::WayOut(s) | Said::Near(s) => Some(s),
            Said::None => None,
        }
    }
}

impl<'a> Reference<'a> {
    fn new(net: &'a StreetNetwork, large: usize) -> Reference<'a> {
        let open = |e: &u32| net.edge_flags[*e as usize] & ALLOWS_CAR != 0;
        let edges = (0..net.n_edges() as u32).filter(open);
        let mut states: Vec<State> = edges.map(|e| entered(net, e, Vec::new())).collect();
        let mut steps: Vec<(usize, usize, u64)> = Vec::new();
        let mut i = 0;
        while i < states.len() {
            let at = states[i].clone();
            for &f in net.out_edges(net.edge_to(at.0 as usize)) {
                let Some(next) = go_on(net, &at, f) else {
                    continue;
                };
                let j = states
                    .iter()
                    .position(|s| *s == next)
                    .unwrap_or(states.len());
                if j == states.len() {
                    states.push(next);
                }
                let along = f64::from(net.pair_length_mm[f as usize / 2]) / 1000.0;
                let along = (along / metres_per_second(net, f)).ceil() as u64;
                steps.push((i, j, (along + turn(net, at.0, f)).max(1)));
            }
            i += 1;
        }
        let n = states.len();
        let between = |ban: u8| {
            let mut secs = vec![vec![FAR; n]; n];
            for (i, row) in secs.iter_mut().enumerate() {
                row[i] = 0;
            }
            for &(i, j, s) in &steps {
                if net.marks(states[j].0 as usize) & ban == 0 {
                    secs[i][j] = secs[i][j].min(s);
                }
            }
            for k in 0..n {
                let by = secs[k].clone();
                for row in secs.iter_mut().filter(|row| row[k] < FAR) {
                    let to = row[k];
                    for (x, y) in row.iter_mut().zip(&by) {
                        *x = (*x).min(to + y);
                    }
                }
            }
            secs
        };
        Reference {
            net,
            secs: (0..SETS as u8).map(between).collect(),
            large: (0..SETS as u8)
                .map(|ban| large_by_hand(net, ban, large))
                .collect(),
            states,
        }
    }

    /// The states that a trip starts in, and those that it ends from, with
    /// the seconds driven before and after: those of `starts` have a walk of
    /// `walked` seconds before them, which no word is about.
    fn ends(
        &self,
        (starts, walked): (&[(u32, i32)], u64),
        to: &Split,
        there: AtEnds,
    ) -> [Vec<(usize, u64)>; 2] {
        let net = self.net;
        let open = |e: u32| net.edge_flags[e as usize] & ALLOWS_CAR != 0;
        let starts = starts.iter().filter(|s| open(s.0)).map(|&(e, secs)| {
            let state = entered(net, e, Vec::new());
            let i = self.states.iter().position(|s| *s == state).unwrap();
            (i, secs as u64 - walked)
        });
        let mut ends = Vec::new();
        for (side, onto) in [to.edge, to.edge + 1].into_iter().enumerate() {
            let (v, mm) = [(to.vertex0, to.distance0_mm), (to.vertex1, to.distance1_mm)][side];
            for (i, at) in self.states.iter().enumerate() {
                if net.edge_to(at.0 as usize) != v as usize {
                    continue;
                }
                if there[side] {
                    ends.push((i, 0));
                } else if open(onto) {
                    // (a connector is followed by no other, and no place is
                    // on one)
                    if go_on(net, at, onto).is_some() {
                        let along = f64::from(mm) / 1000.0 / metres_per_second(net, onto);
                        ends.push((i, turn(net, at.0, onto) + (along + 0.5).floor() as u64));
                    }
                }
            }
        }
        [starts.collect(), ends]
    }

    /// The fastest from one of some states to one of others.
    fn fastest(&self, from: &[(usize, u64)], to: &[(usize, u64)], ban: u8) -> u64 {
        let ways = from.iter().flat_map(|a| to.iter().map(move |b| (a, b)));
        let secs =
            |(a, b): (&(usize, u64), &(usize, u64))| a.1 + self.secs[ban as usize][a.0][b.0] + b.1;
        ways.map(secs).min().unwrap_or(FAR).min(FAR)
    }

    /// The ends of the way out of some states, or into them, and its
    /// seconds; these states when they are not cut off.
    fn way_out(&self, at: &[(usize, u64)], back: bool, ban: u8) -> (Vec<(usize, u64)>, u64, bool) {
        let large =
            (0..self.states.len()).filter(|&x| self.large[ban as usize][self.states[x].0 as usize]);
        let large: Vec<(usize, u64)> = large.map(|x| (x, 0)).collect();
        let to = |at: &[(usize, u64)], x: (usize, u64), ban: u8| match back {
            false => self.fastest(at, &[x], ban),
            true => self.fastest(&[x], at, ban),
        };
        if large.iter().any(|&x| to(at, x, ban) < FAR) {
            return (at.to_vec(), 0, false);
        }
        let secs = large.iter().map(|&x| (x.0, to(at, x, ban & FERRY)));
        let secs: Vec<(usize, u64)> = secs.collect();
        let least = secs.iter().map(|x| x.1).min().unwrap_or(FAR);
        let gates = secs.into_iter().filter(|x| x.1 == least && least < FAR);
        (gates.collect(), least, true)
    }

    /// A trip under one ban, driven for `limit` seconds at most. At a
    /// junction the streets that the car starts along are entered
    /// (`entered`), as any other on the way is; but when it is cut off
    /// without those to keep off, it is on them.
    fn trip(
        &self,
        [starts, ends]: &[Vec<(usize, u64)>; 2],
        entered: bool,
        ban: u8,
        limit: u64,
    ) -> Said {
        let without = |ban: u8| -> Vec<(usize, u64)> {
            let marks = |x: &(usize, u64)| self.net.marks(self.states[x.0].0 as usize);
            let starts = starts.iter().copied();
            starts.filter(|x| !entered || marks(x) & ban == 0).collect()
        };
        let (keeping, starts) = (&without(ban), &without(ban & FERRY));
        let kept = self.fastest(keeping, ends, ban);
        if kept <= limit {
            return Said::Kept(kept);
        }
        let (out, out_s, a) = self.way_out(keeping, false, ban);
        if a && entered {
            return self.trip(&[starts.clone(), ends.clone()], false, ban, limit);
        }
        let (into, in_s, b) = self.way_out(ends, true, ban);
        if (!a && !b) || out_s.max(in_s) > limit {
            return Said::None;
        }
        let near = self.fastest(starts, ends, ban & FERRY);
        if near <= limit.min(out_s + in_s) {
            return Said::Near(near);
        }
        match self.fastest(&out, &into, ban) {
            secs if secs <= limit => Said::WayOut(secs),
            _ => Said::None,
        }
    }
}

#[derive(Debug, Default)]
struct Seen {
    kept: usize,
    ways_out: usize,
    near: usize,
    none: usize,
    /// Trips that gave up so many features.
    given_up: [usize; 4],
}

impl Seen {
    fn note(&mut self, said: Said) {
        *match said {
            Said::Kept(_) => &mut self.kept,
            Said::WayOut(_) => &mut self.ways_out,
            Said::Near(_) => &mut self.near,
            Said::None => &mut self.none,
        } += 1;
    }
}

/// The ways out, on networks of a few streets that are on no map, for every
/// pair of places and set of marks, with the hierarchy and without.
#[test]
fn ways_out_are_what_the_words_say_on_random_networks() {
    let n = std::env::var("PEABIRU_RANDOM_NETWORKS")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(400);
    let mut seen = Seen::default();
    // origins with streets that only a way out may take
    let mut fewer = 0;
    // and those of them that are cut off, and so are on these streets
    let mut on_them = 0;
    for seed in 1..=n {
        let mut rng = Rng(u64::wrapping_mul(seed, 0xa076_1d64_78bd_642f));
        let net = random_network(&mut rng);
        let large = 1 + below(&mut rng, 9);
        let net = with_marks(net, &mut rng, large);
        let said = Reference::new(&net, large);
        for (ban, by_hand) in said.large.iter().enumerate().skip(1) {
            let features = net.features.as_ref().unwrap();
            for (e, &large) in by_hand.iter().enumerate() {
                assert_eq!(features.in_large_part(e as u32, ban as u8), large, "{seed}");
            }
        }
        let (h, _) = CarHierarchy::of(&net, 1, &CancelToken::new(), |_, _| ()).unwrap();
        let open = |e: u32| net.edge_flags[e as usize] & ALLOWS_CAR != 0;
        for mut o in places(&net, &mut rng) {
            let heading = (!open(o.edge) || !open(o.edge + 1) || chance(&mut rng, 2))
                .then(|| o.edge + u32::from(!open(o.edge)));
            // or the junction where its street starts, with all that leave it
            let mut out = Vec::new();
            if chance(&mut rng, 3) {
                let at = |x: &Split| (x.distance0_mm, x.distance1_mm);
                out = net.out_edges(o.vertex0 as usize).to_vec();
                out.retain(|&e| open(e) && net.edge_flags[e as usize] & LINK == 0);
                out.sort_by_key(|&e| net.marks(e as usize));
                (o.distance0_mm, o.distance1_mm) = (0, at(&o).0 + at(&o).1);
            }
            let origin = |ban: u8| {
                if out.is_empty() {
                    return router(&net, &o, heading, 0);
                }
                let mut r: Option<crate::street::p2p::Router> = None;
                for &e in out.iter().filter(|&&e| net.marks(e as usize) & ban == 0) {
                    let (k, mm) = (e / 2, net.pair_length_mm[e as usize / 2]);
                    let split = Split {
                        edge: 2 * k,
                        vertex0: net.pair_from[k as usize],
                        vertex1: net.pair_to[k as usize],
                        distance0_mm: if e % 2 == 0 { 0 } else { mm },
                        distance1_mm: if e % 2 == 0 { mm } else { 0 },
                        ..o
                    };
                    match &mut r {
                        None => r = Some(router(&net, &split, Some(e), 0)),
                        Some(r) => r.set_origin_heading(split, Some(e)),
                    }
                }
                r.unwrap_or_else(|| {
                    let mut none = router(&net, &o, None, 0);
                    none.states.clear();
                    none
                })
            };
            for d in places(&net, &mut rng) {
                let both = open(d.edge) && open(d.edge + 1);
                let there = [!both && d.distance0_mm == 0, !both && d.distance1_mm == 0];
                for ban in 1..SETS as u8 {
                    let mut r = origin(ban & FERRY);
                    let mut starts = r.starts();
                    let keeps = |e: u32| out.is_empty() || net.marks(e as usize) & ban == 0;
                    starts.sort_by_key(|s| !keeps(s.0));
                    let mut keep = starts.iter().filter(|s| keeps(s.0)).count();
                    if keep < starts.len() {
                        fewer += 1;
                        let alone =
                            [None, Some(&h)].map(|h| is_cut_off(&net, h, &starts[..keep], ban));
                        assert_eq!(alone[0], alone[1], "{seed}");
                        if alone[0] {
                            keep = starts.len();
                            on_them += 1;
                        }
                    }
                    let entered = !out.is_empty();
                    let walked = off_street_s(&o, r.req.walk);
                    let ends = said.ends((&starts, walked as u64), &d, there);
                    let free = said.trip(&ends, entered, ban, FAR - 1);
                    let close = free.secs().map_or(50, |s| s as usize + 2);
                    for limit in [0, walked + 1 + below(&mut rng, close) as i32] {
                        // (that of the clock, which starts with the walk)
                        let most = if limit == 0 {
                            FAR - 1
                        } else {
                            (limit - walked) as u64
                        };
                        let want = said.trip(&ends, entered, ban, most);
                        if matches!(want, Said::Kept(_)) {
                            seen.note(want);
                            continue;
                        }
                        seen.note(want);
                        let ask = Ask {
                            starts: &starts,
                            keep,
                            walked,
                            to: &d,
                            there,
                            limit,
                            ban,
                            estimate: false,
                        };
                        for h in [None, Some(&h)] {
                            let about = format!(
                                "seed {seed}, {o:?} {heading:?} to {d:?}, ban {ban}, limit \
                                 {limit}, hierarchy {}",
                                h.is_some()
                            );
                            let got = with_ways_out(&net, h, &ask).expect("a good hierarchy");
                            let secs = got.as_ref().map(|t| (t.secs - walked) as u64);
                            assert_eq!(secs, want.secs(), "{about}: {want:?}");
                            let Some(trip) = got else { continue };
                            let start = *starts.iter().find(|x| x.0 == trip.edges[0]).unwrap();
                            let by_edges = cost(&net, &trip, start, &d, there);
                            assert_eq!(by_edges, Some(trip.secs), "{about}");
                            r = origin(ban & FERRY);
                            r.set_there(there);
                            assert!(r.drive(&trip, &d).is_some(), "{about}");
                            let ferry = |&e: &u32| net.marks(e as usize) & ban & FERRY != 0;
                            assert!(!trip.edges[1..].iter().any(ferry), "{about}");
                        }
                    }
                }
            }
        }
    }
    println!("{seen:?}");
    assert!(seen.kept > 10_000 && seen.ways_out > 2_000 && seen.near > 2_000);
    assert!(seen.none > 10_000 && fewer > 2_000, "{fewer}");
    assert!(on_them > 500 && fewer > on_them + 500, "{fewer} {on_them}");
}

/// A town of `n` by `n` blocks with some streets closed one way, and tolls,
/// ferries and unpaved streets: these in patches, with ends that only they
/// lead to, and all three over the river that some of the towns have.
fn town(rng: &mut Rng, n: usize, large: usize) -> StreetNetwork {
    let ex = jittered_grid(rng, n, -8.0, -34.9, 0.002);
    let mut net = crate::street::build::network_from_extract(ex);
    let n_pairs = net.pair_from.len();
    for k in 0..n_pairs {
        if chance(rng, 6) {
            net.edge_flags[2 * k + below(rng, 2)] &= !ALLOWS_CAR;
        }
        for e in [2 * k, 2 * k + 1] {
            net.edge_speed_cms[e] = 300 + below(rng, 2_000) as i16;
        }
    }
    let middle = |_: usize, rng: &mut Rng| below(rng, net.n_vertices());
    let patches: Vec<(usize, i64)> = (0..1 + below(rng, 3))
        .map(|i| (middle(i, rng), 20_000 + below(rng, 50_000) as i64))
        .collect();
    let in_patch = |k: usize| {
        let v = net.pair_from[k] as usize;
        patches.iter().any(|&(at, r)| {
            let d = [net.v_lat[v] - net.v_lat[at], net.v_lon[v] - net.v_lon[at]];
            d.iter().map(|&x| i64::from(x).pow(2)).sum::<i64>() < r * r
        })
    };
    let lon = |x: f64| ((-34.9 + x * 0.002 * (n - 1) as f64) * 1e7) as i32;
    let river = match chance(rng, 2) {
        true => lon(0.5),
        false => lon(-1.0),
    };
    let crossing = 1 + below(rng, 7) as u8;
    let one_in = [4 + below(rng, 12), 4 + below(rng, 12), 6 + below(rng, 12)];
    let marks: Vec<(u8, u8)> = (0..n_pairs)
        .map(|k| {
            // a river, in some towns, that is only crossed by marked streets
            let east = |v: u32| net.v_lon[v as usize] > river;
            if east(net.pair_from[k]) != east(net.pair_to[k]) {
                return (crossing, 0);
            }
            let toll = u8::from(chance(rng, one_in[0])) * TOLL;
            if chance(rng, one_in[1]) {
                return (toll | FERRY, 0);
            }
            let unpaved = in_patch(k) || chance(rng, one_in[2]);
            (toll | (u8::from(unpaved) * UNPAVED), 0)
        })
        .collect();
    for (k, _) in marks.iter().enumerate().filter(|m| m.1 .0 & FERRY != 0) {
        net.edge_flags[2 * k] &= !LINKABLE;
        net.edge_flags[2 * k + 1] &= !LINKABLE;
    }
    net.features = Some(RoadFeatures::of_pairs(marks.into_iter()));
    net.find_parts_of(large);
    net
}

/// The whole of it, from points on a map: what is kept, what is given up
/// and in which order, and the seconds.
#[test]
fn trips_give_up_as_little_as_can_be() {
    let n = std::env::var("PEABIRU_RANDOM_TOWNS")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(60);
    let mut seen = Seen::default();
    let (mut all_kept, mut along) = (0, 0);
    // Trips that give up something for a destination on a one-way street, and
    // those that end on another for it.
    let mut one_ways = [0; 2];
    let mut junctions = 0;
    for seed in 1..=n {
        let mut rng = Rng(u64::wrapping_mul(seed, 0xe703_7ed1_a0b4_28db));
        let (size, large) = (7 + below(&mut rng, 2), 2 + below(&mut rng, 40));
        let mut net = town(&mut rng, size, large);
        let said = net.clone();
        let said = Reference::new(&said, large);
        let plain = net.clone();
        let (h, _) = CarHierarchy::of(&net, 1, &CancelToken::new(), |_, _| ()).unwrap();
        net.car_hierarchy = Some(std::sync::Arc::new(h));
        let span = 0.002 * (size - 1) as f64;
        for _ in 0..40 {
            let point = |rng: &mut Rng| (-8.0 + rng.unit() * span, -34.9 + rng.unit() * span);
            let (mut o, mut d) = (point(&mut rng), point(&mut rng));
            // some at junctions, exactly
            for at in [&mut o, &mut d] {
                if chance(&mut rng, 3) {
                    let v = below(&mut rng, net.n_vertices());
                    *at = (f64::from(net.v_lat[v]) / 1e7, f64::from(net.v_lon[v]) / 1e7);
                }
            }
            let mut p = ItineraryParams {
                mode: Mode::Car,
                ..ItineraryParams::default()
            };
            if chance(&mut rng, 3) {
                p.max_trip_duration = 1 + below(&mut rng, 6) as i32;
            }
            p.walk_speed = [3.6, 0.5, 500.0][below(&mut rng, 3)];
            let mut scratch = Vec::new();
            let (Some(os), Some(ds)) = (
                find_split_driving(&net, o.0, o.1, &mut scratch),
                find_split_driving(&net, d.0, d.1, &mut scratch),
            ) else {
                continue;
            };
            let one_way = |s: &Split| {
                let open = |e: u32| net.edge_flags[e as usize] & ALLOWS_CAR != 0;
                !open(s.edge) || !open(s.edge + 1)
            };
            let heading = one_way(&os)
                .then(|| os.edge + u32::from(net.edge_flags[os.edge as usize] & ALLOWS_CAR == 0));
            let r = router(&net, &os, heading, 0);
            let mut starts = r.starts();
            // all of it is of what is driven, however fast one walks
            let walked = off_street_s(&os, r.req.walk) as u64;
            // from a junction, any street that starts there, all of it
            let is_at =
                |v: usize, s: &Split| (net.v_lat[v], net.v_lon[v]) == (s.fixed_lat, s.fixed_lon);
            let junction = (0..net.n_vertices()).find(|&v| is_at(v, &os));
            let out = junction.map_or(Vec::new(), |v| {
                let open = |e: &u32| net.edge_flags[*e as usize] & ALLOWS_CAR != 0;
                let out = net.out_edges(v).iter().copied().filter(open);
                out.collect::<Vec<u32>>()
            });
            let entered = !out.is_empty();
            if entered {
                junctions += 1;
                let secs = |e: u32| {
                    let metres = net.pair_length_mm[e as usize / 2] / 1000;
                    (metres as f32 / metres_per_second(&net, e) as f32) as i32
                };
                starts = out.iter().map(|&e| (e, secs(e) + walked as i32)).collect();
            }
            let to = |ds: &Split| {
                let ends = said.ends((&starts, walked), ds, at_ends(&net, ds));
                if entered {
                    // to itself, or to a place on one of these streets
                    let mm_per_second = |e: u32| i32::from(net.edge_speed_cms[e as usize]) * 10;
                    let part = |e: u32| match e % 2 {
                        0 => ds.distance0_mm,
                        _ => ds.distance1_mm,
                    };
                    let onto = out.iter().copied().filter(|&e| e / 2 == ds.edge / 2);
                    let secs = onto.map(|e| (part(e) / mm_per_second(e)) as u64);
                    let here = junction.is_some_and(|v| is_at(v, ds)).then_some(0);
                    return (ends, secs.chain(here).min());
                }
                let straight = r.along_segment(&os, ds);
                let straight = straight.filter(|a| heading.map_or(true, |h| h == a.edge));
                (ends, straight.map(|a| a.dur as u64 - walked))
            };
            // the street of the destination, whatever has to be given up to
            // get there; then, when it is a one-way street, the nearest with
            // two ways
            let mut places = vec![to(&ds)];
            if one_way(&ds) {
                let two_ways = find_split(&net, d.0, d.1, Mode::Car, &mut scratch);
                places.extend(two_ways.map(|ds| to(&ds)));
            }
            let limit = (p.max_trip_duration.min(p.max_car_time) * 60) as u64;
            for ban in 1..SETS as u8 {
                let mut want = (Said::None, 0);
                let tries = (0..places.len()).flat_map(|i| given_up(ban).map(move |up| (i, up)));
                for (i, up) in tries {
                    let (ends, straight) = &places[i];
                    let ban = ban & !up;
                    let mut said = said.trip(ends, entered, ban, limit);
                    if let Some(secs) = straight.filter(|&secs| secs <= limit) {
                        // no street is entered
                        said = match said {
                            Said::Kept(s) => Said::Kept(s.min(secs)),
                            _ => Said::Kept(secs),
                        };
                    }
                    want = (said, up);
                    if said != Said::None {
                        one_ways[i] += usize::from(places.len() > 1 && up != 0);
                        break;
                    }
                }
                seen.note(want.0);
                p.avoid = RoadFeature::of_marks(ban);
                for net in [&plain, &net] {
                    let drive = Drive {
                        bearing: None,
                        search: net.car_hierarchy.is_none(),
                    };
                    let via = &mut ViaOrders::default();
                    let way = direct_way(net, &p, o, d, &mut scratch, via, Some(drive)).unwrap();
                    let about = format!("seed {seed}, {o:?} to {d:?}, ban {ban}: {want:?}");
                    let off = |w: &DirectWay| {
                        let walk = w.router.req.walk;
                        off_street_s(&w.origin, walk) + off_street_s(&w.destination, walk)
                    };
                    let got = way.as_ref().map(|w| (w.seconds() - off(w)) as u64);
                    assert_eq!(got, want.0.secs(), "{about}");
                    let Some(way) = way else { continue };
                    assert_eq!(way.given_up, want.1, "{about}");
                    seen.given_up[want.1.count_ones() as usize] += 1;
                    let DirectRoute::Search(last) = way.route else {
                        along += 1;
                        continue;
                    };
                    let path = way.router.path(last);
                    let entered = &path[1..path.len() - 1];
                    let marks = entered.iter().fold(0, |all, &s| {
                        all | net.marks(way.router.states[s as usize].back_edge as usize)
                    });
                    match want.0 {
                        Said::Kept(_) => assert_eq!(marks & ban & !want.1, 0, "{about}"),
                        _ => assert_eq!(marks & ban & !want.1 & FERRY, 0, "{about}"),
                    }
                    all_kept += usize::from(marks & ban == 0);
                }
            }
        }
        // with the hierarchy the tables of the search, which are of the
        // whole network, are never made
        assert!(net.car_bound.get().is_none(), "seed {seed}");
    }
    println!(
        "{seen:?}, {all_kept} without any of it, {along} along a street, {one_ways:?}, {junctions}"
    );
    assert!(seen.kept > 2_000 && seen.ways_out > 200 && seen.near > 50 && seen.none > 50);
    assert!(seen.given_up[1..].iter().all(|&n| n > 50));
    assert!(one_ways.iter().all(|&n| n > 20) && junctions > 500);
}

/// How fast one walks to the streets and from them changes neither which
/// pairs of the directions have a trip nor the seconds of any, whatever they
/// keep off, with the hierarchy and without.
#[test]
fn the_walking_speed_changes_no_drive() {
    let mut kept = 0;
    for seed in 1..=20u64 {
        let mut rng = Rng(u64::wrapping_mul(seed, 0xe703_7ed1_a0b4_28db));
        let (size, large) = (7 + below(&mut rng, 2), 2 + below(&mut rng, 40));
        let mut net = town(&mut rng, size, large);
        let plain = net.clone();
        let (h, _) = CarHierarchy::of(&net, 1, &CancelToken::new(), |_, _| ()).unwrap();
        net.car_hierarchy = Some(std::sync::Arc::new(h));
        let span = 0.002 * (size - 1) as f64;
        for _ in 0..40 {
            let point = |rng: &mut Rng| (-8.0 + rng.unit() * span, -34.9 + rng.unit() * span);
            let (o, d) = (point(&mut rng), point(&mut rng));
            let minutes = if chance(&mut rng, 3) { 1 } else { 120 };
            for ban in 1..SETS as u8 {
                let mut all = Vec::new();
                for net in [&plain, &net] {
                    for walk_speed in [3.6, 1.0, 5.0, 500.0] {
                        let p = ItineraryParams {
                            mode: Mode::Car,
                            walk_speed,
                            max_trip_duration: minutes,
                            avoid: RoadFeature::of_marks(ban),
                            ..ItineraryParams::default()
                        };
                        let drive = Drive {
                            bearing: None,
                            search: net.car_hierarchy.is_none(),
                        };
                        let via = &mut ViaOrders::default();
                        let way = direct_way(net, &p, o, d, &mut Vec::new(), via, Some(drive));
                        all.push(way.unwrap().map(|w| {
                            let walk = w.router.req.walk;
                            let off =
                                off_street_s(&w.origin, walk) + off_street_s(&w.destination, walk);
                            (w.seconds() - off, w.given_up)
                        }));
                    }
                }
                let about = format!("seed {seed}, {o:?} to {d:?}, ban {ban}: {all:?}");
                assert!(all.iter().all(|x| *x == all[0]), "{about}");
                kept += usize::from(all[0].is_some_and(|x| x.1 == 0));
            }
        }
    }
    assert!(kept > 2_000, "{kept}");
}

/// An itinerary that keeps the ban in just as long as the limit keeps it, as
/// the directions do.
#[test]
fn a_ban_is_not_given_up_at_the_limit() {
    let (mut kept, mut by_drive) = (0, 0);
    for seed in 1..=12u64 {
        let mut rng = Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15));
        let size = 7;
        let plain = town(&mut rng, size, 20);
        let mut net = plain.clone();
        let (h, _) = CarHierarchy::of(&net, 1, &CancelToken::new(), |_, _| ()).unwrap();
        net.car_hierarchy = Some(std::sync::Arc::new(h));
        for _ in 0..1_500 {
            // at junctions, where all the seconds are those of whole edges
            let mut at = || {
                let v = below(&mut rng, size * size);
                (f64::from(net.v_lat[v]) / 1e7, f64::from(net.v_lon[v]) / 1e7)
            };
            let (o, d) = (at(), at());
            let go = |net: &StreetNetwork, minutes: i32, drive: Option<Drive>| {
                let p = ItineraryParams {
                    mode: Mode::Car,
                    max_trip_duration: minutes,
                    avoid: vec![RoadFeature::Toll],
                    ..ItineraryParams::default()
                };
                let via = &mut ViaOrders::default();
                let way = direct_way(net, &p, o, d, &mut Vec::new(), via, drive).unwrap();
                way.map(|w| (w.seconds(), w.given_up))
            };
            for drive in [
                None,
                Some(Drive {
                    bearing: None,
                    search: true,
                }),
            ] {
                let Some((secs, 0)) = go(&plain, 120, drive) else {
                    continue;
                };
                if secs == 0 || secs % 60 != 0 {
                    continue;
                }
                for net in [&plain, &net] {
                    let about = format!("seed {seed}, {o:?} to {d:?}, {secs} s");
                    assert_eq!(go(net, secs / 60, drive), Some((secs, 0)), "{about}");
                }
                *(if drive.is_some() {
                    &mut by_drive
                } else {
                    &mut kept
                }) += 1;
            }
        }
    }
    assert!(kept > 50 && by_drive > 50, "{kept}, {by_drive}");
}
