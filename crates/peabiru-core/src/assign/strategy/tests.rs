//! The strategies on networks of a few stops and lines, where the answer
//! is known in closed form, and on random small networks against two
//! brute forces: every strategy listed one by one, and the fixed point of
//! the expected times with every set of lines tried at every stop.

use super::*;
use crate::street::link::tests::Rng;
use std::collections::BTreeMap;

const MIN: f64 = 60.0;
const FAR: f64 = 1e15;

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9 * a.abs().max(b.abs()).max(1.0)
}

/// A line for the tests: stops, headway in seconds, rides and dwells.
#[derive(Debug, Clone)]
struct TestLine {
    stops: Vec<u32>,
    headway: f64,
    ride: Vec<f64>,
    dwell: Vec<f64>,
    pickups: Vec<bool>,
    dropoffs: Vec<bool>,
}

fn line(stops: &[u32], headway_min: f64, ride_min: &[f64]) -> TestLine {
    TestLine {
        stops: stops.to_vec(),
        headway: headway_min * MIN,
        ride: ride_min.iter().map(|r| r * MIN).collect(),
        dwell: vec![0.0; stops.len()],
        pickups: vec![true; stops.len()],
        dropoffs: vec![true; stops.len()],
    }
}

fn lines_of(n_stops: usize, lines: &[TestLine], walks: &[(u32, u32, f64)]) -> Lines {
    Lines::new(
        n_stops,
        lines.iter().map(|l| LineSpec {
            stops: &l.stops,
            pickups: &l.pickups,
            dropoffs: &l.dropoffs,
            service: Some((1.0 / l.headway, l.ride.clone(), l.dwell.clone())),
        }),
        walks,
    )
}

fn model(wait_factor: f64, board: f64, max_rides: usize) -> Model {
    Model {
        wait_factor,
        board,
        max_rides,
        limit: FAR,
    }
}

/// The loads of a destination by segment, and the boardings and
/// alightings by stop.
#[derive(Debug, Default, PartialEq)]
struct Flows {
    load: BTreeMap<u32, f64>,
    boardings: BTreeMap<u32, f64>,
    first: BTreeMap<u32, f64>,
    alightings: BTreeMap<u32, f64>,
}

impl Flows {
    fn of(lines: &Lines, load: &DestLoad) -> Flows {
        let mut f = Flows::default();
        for &(seg, v, _) in &load.segments {
            *f.load.entry(seg).or_insert(0.0) += v;
        }
        for &(seg, v, first) in &load.boardings {
            *f.boardings.entry(lines.from[seg as usize]).or_insert(0.0) += v;
            if first {
                *f.first.entry(lines.from[seg as usize]).or_insert(0.0) += v;
            }
        }
        for &(seg, v) in &load.alightings {
            *f.alightings.entry(lines.to[seg as usize]).or_insert(0.0) += v;
        }
        f
    }

    fn assert_close(&self, other: &Flows, what: &str) {
        let same = |a: &BTreeMap<u32, f64>, b: &BTreeMap<u32, f64>| {
            let keys: std::collections::BTreeSet<u32> = a.keys().chain(b.keys()).copied().collect();
            keys.iter().all(|k| {
                let (x, y) = (
                    a.get(k).copied().unwrap_or(0.0),
                    b.get(k).copied().unwrap_or(0.0),
                );
                (x - y).abs() <= 1e-9
            })
        };
        assert!(
            same(&self.load, &other.load)
                && same(&self.boardings, &other.boardings)
                && same(&self.first, &other.first)
                && same(&self.alightings, &other.alightings),
            "{what}:\n{self:?}\n{other:?}"
        );
    }
}

/// The strategy to the stops of `egress` and the load of `passengers`
/// who start by boarding at each stop of `from`: the expected seconds of
/// each (in all, waiting, walking, rides) and the flows.
fn solve(
    lines: &Lines,
    m: &Model,
    egress: &[(u32, f64)],
    from: &[(u32, f64)],
) -> (Vec<Option<[f64; 4]>>, Flows) {
    let mut search = Search::default();
    // a search that has worked on something else gives the same
    search.run(lines, m, &[(0, 1.0)]);
    search.run(lines, m, egress);
    let times: Vec<Option<[f64; 4]>> = from
        .iter()
        .map(|&(s, _)| search.boarding(s as usize))
        .collect();
    for (&(s, v), t) in from.iter().zip(&times) {
        if t.is_some() {
            search.inject(s as usize, v);
        }
    }
    let mut load = DestLoad::default();
    search.load(lines, &mut load);
    (times, Flows::of(lines, &load))
}

fn minutes(t: Option<[f64; 4]>) -> f64 {
    t.expect("a strategy")[0] / MIN
}

/// The network of four stops and four lines that the model is usually
/// shown on (stops A, X, Y, B = 0, 1, 2, 3; times in minutes):
///
/// - line 1, every 12: A to B in 25;
/// - line 2, every 12: A to X in 7, X to Y in 6;
/// - line 3, every 30: X to Y in 4, Y to B in 4;
/// - line 4, every 6: Y to B in 10.
///
/// From A to B, with waits of half the combined headway. By hand, from
/// the destination backwards:
///
/// - at Y, lines 3 and 4 pass together 1/30 + 1/6 = 1/5 per minute: wait
///   2.5, then 4 with probability 1/6 and 10 with 5/6: 2.5 + 9 = 11.5
///   (line 4 alone: 3 + 10 = 13; line 3 alone: 15 + 4 = 19);
/// - on line 2 at X: staying on to Y costs 6 + 11.5 = 17.5; alighting at
///   X to take line 3 (wait 15, then 8 to B) or line 2 again is worse, so
///   those on board stay;
/// - at A, line 1 is 25 from its departure and line 2 is 7 + 17.5 = 24.5:
///   together 1/6 per minute, wait 3, then 24.75 on average: 27.75
///   (line 2 alone: 6 + 24.5 = 30.5; line 1 alone: 6 + 25 = 31).
///
/// Of one traveller, half boards line 1 and half line 2; the half on
/// line 2 alights at Y, where 1/6 of it boards line 3 and 5/6 line 4.
#[test]
fn the_four_stops_and_four_lines() {
    let net = [
        line(&[0, 3], 12.0, &[25.0]),
        line(&[0, 1, 2], 12.0, &[7.0, 6.0]),
        line(&[1, 2, 3], 30.0, &[4.0, 4.0]),
        line(&[2, 3], 6.0, &[10.0]),
    ];
    let lines = lines_of(4, &net, &[]);
    let from = [(0, 1.0), (1, 0.0), (2, 0.0)];
    let (times, flows) = solve(&lines, &model(0.5, 0.0, 3), &[(3, 0.0)], &from);
    assert!(close(minutes(times[0]), 27.75), "{times:?}");
    assert!(close(minutes(times[2]), 11.5));
    // at X: line 3 (15 + 8 = 23 alone) with line 2 (6 + 17.5 from its
    // departure): 7/60 per minute, wait 30/7, then (2 x 8 + 5 x 17.5) / 7
    assert!(close(minutes(times[1]), (30.0 + 16.0 + 87.5) / 7.0));
    let [_, wait, walk, rides] = times[0].unwrap();
    // waits: 3 at A and, for half, 2.5 at Y; rides: 1 or 2
    assert!(close(wait / MIN, 3.0 + 1.25) && walk == 0.0 && close(rides, 1.5));
    // segments: line 1 (0), line 2 (1, 2), line 3 (3, 4), line 4 (5)
    let want: BTreeMap<u32, f64> = [(0, 0.5), (1, 0.5), (2, 0.5), (4, 0.5 / 6.0), (5, 2.5 / 6.0)]
        .into_iter()
        .collect();
    assert_eq!(flows.load.len(), want.len());
    for (seg, v) in &want {
        assert!(close(flows.load[seg], *v), "segment {seg}: {flows:?}");
    }
    assert!(close(flows.boardings[&0], 1.0) && close(flows.boardings[&2], 0.5));
    assert!(close(flows.first[&0], 1.0) && !flows.first.contains_key(&2));
    assert!(close(flows.alightings[&2], 0.5) && close(flows.alightings[&3], 1.0));

    // with waits of a whole combined headway (vehicles at random) the
    // same lines are attractive and every wait doubles
    let (times, _) = solve(&lines, &model(1.0, 0.0, 3), &[(3, 0.0)], &from);
    // at Y 5 + 9 = 14; at A 6 + (25 + 7 + 6 + 14) / 2 = 32
    assert!(close(minutes(times[2]), 14.0) && close(minutes(times[0]), 32.0));

    // one ride only: line 1 alone, 6 + 25
    let (times, flows) = solve(&lines, &model(0.5, 0.0, 1), &[(3, 0.0)], &from);
    assert!(close(minutes(times[0]), 31.0));
    assert_eq!(flows.load.keys().copied().collect::<Vec<_>>(), [0]);
    // from X, line 3 alone: 15 + 8
    assert!(close(minutes(times[1]), 23.0));
}

/// Two lines between the same two stops. The slower is attractive exactly
/// when its ride is below the expected time of the faster alone, and the
/// passengers are shared by frequency.
#[test]
fn two_lines_between_two_stops() {
    // fast: every 10, 20 minutes; alone 5 + 20 = 25
    let fast = line(&[0, 1], 10.0, &[20.0]);
    let run = |slow: TestLine| {
        let lines = lines_of(2, &[fast.clone(), slow], &[]);
        solve(&lines, &model(0.5, 0.0, 3), &[(1, 0.0)], &[(0, 12.0)])
    };
    // slow: every 5, 24 minutes: attractive (24 < 25). Together 3/10 per
    // minute: wait 5/3, ride (20 + 2 x 24) / 3
    let (times, flows) = run(line(&[0, 1], 5.0, &[24.0]));
    assert!(close(minutes(times[0]), 5.0 / 3.0 + 68.0 / 3.0));
    assert!(close(flows.load[&0], 4.0) && close(flows.load[&1], 8.0));
    // slow: 25 minutes, the expected time of the fast alone: not
    // attractive (nothing is gained)
    let (times, flows) = run(line(&[0, 1], 5.0, &[25.0]));
    assert!(close(minutes(times[0]), 25.0));
    assert!(close(flows.load[&0], 12.0) && !flows.load.contains_key(&1));
    // slow: 26 minutes: not attractive
    let (times, flows) = run(line(&[0, 1], 5.0, &[26.0]));
    assert!(close(minutes(times[0]), 25.0));
    assert!(close(flows.load[&0], 12.0) && !flows.load.contains_key(&1));
}

/// A fast line that seldom comes and a slow one that comes often. The
/// line of the shortest ride is always attractive (boarding it when it
/// comes first can only help), so the fast line is: the question is only
/// whether the slow one is, and how few board the fast one.
#[test]
fn a_fast_line_that_seldom_comes() {
    // fast: every 60, 10 minutes (alone 40); slow: every 5, 30 minutes
    // (alone 32.5). Together 13/60 per minute: wait 30/13, ride
    // (10 + 12 x 30) / 13: 400/13 = 30.77, better than either alone
    let net = [line(&[0, 1], 60.0, &[10.0]), line(&[0, 1], 5.0, &[30.0])];
    let lines = lines_of(2, &net, &[]);
    let (times, flows) = solve(&lines, &model(0.5, 0.0, 3), &[(1, 0.0)], &[(0, 13.0)]);
    assert!(close(minutes(times[0]), 400.0 / 13.0));
    assert!(close(flows.load[&0], 1.0) && close(flows.load[&1], 12.0));
    // slow in 45 minutes: above the 40 of the fast alone, so everyone
    // waits for the fast line, however seldom it comes
    let net = [line(&[0, 1], 60.0, &[10.0]), line(&[0, 1], 5.0, &[45.0])];
    let lines = lines_of(2, &net, &[]);
    let (times, flows) = solve(&lines, &model(0.5, 0.0, 3), &[(1, 0.0)], &[(0, 13.0)]);
    assert!(close(minutes(times[0]), 40.0));
    assert!(close(flows.load[&0], 13.0) && !flows.load.contains_key(&1));
}

/// A transfer with a walk, and the seconds of boarding: line 1 from stop
/// 0 to 1, a walk of 3 minutes from 1 to 2, line 2 from 2 to 3, and an
/// egress of 2 minutes.
#[test]
fn a_transfer_with_a_walk() {
    let net = [line(&[0, 1], 10.0, &[8.0]), line(&[2, 3], 20.0, &[5.0])];
    let lines = lines_of(4, &net, &[(1, 2, 180.0)]);
    let m = model(0.5, 60.0, 3);
    let (times, flows) = solve(&lines, &m, &[(3, 120.0)], &[(0, 7.0)]);
    let [total, wait, walk, rides] = times[0].unwrap();
    // 1 + 5 + 8, walk 3, 1 + 10 + 5, walk 2
    assert!(close(total / MIN, 35.0) && close(wait / MIN, 17.0));
    assert!(close(walk / MIN, 5.0) && close(rides, 2.0));
    assert!(close(flows.load[&0], 7.0) && close(flows.load[&1], 7.0));
    assert!(close(flows.first[&0], 7.0) && close(flows.boardings[&2], 7.0));
    assert!(!flows.first.contains_key(&2));
    // with one ride there is no strategy
    let (times, _) = solve(&lines, &model(0.5, 60.0, 1), &[(3, 120.0)], &[(0, 7.0)]);
    assert!(times[0].is_none());
    // a limit below the expected time: no strategy either
    let mut m = model(0.5, 60.0, 3);
    m.limit = 34.9 * MIN;
    let (times, flows) = solve(&lines, &m, &[(3, 120.0)], &[(0, 7.0)]);
    assert!(times[0].is_none() && flows.load.is_empty());
    m.limit = 35.01 * MIN;
    let (times, _) = solve(&lines, &m, &[(3, 120.0)], &[(0, 7.0)]);
    assert!(close(minutes(times[0]), 35.0));
}

/// Lines in common over part of a route. Line 1 runs 0-1-2 and line 2
/// runs 1-2-3; the destination is stop 2. Those who board line 1 at 0
/// stay on at 1; those who start at 1 take whichever comes first.
#[test]
fn lines_in_common_over_part_of_a_route() {
    let mut one = line(&[0, 1, 2], 10.0, &[6.0, 9.0]);
    one.dwell[1] = 30.0;
    let two = line(&[1, 2, 3], 15.0, &[7.0, 4.0]);
    let lines = lines_of(4, &[one, two], &[]);
    let from = [(0, 10.0), (1, 5.0)];
    let (times, flows) = solve(&lines, &model(0.5, 0.0, 3), &[(2, 0.0)], &from);
    // from 0: wait 5, ride 6, stand 0.5, ride 9
    assert!(close(minutes(times[0]), 20.5));
    // from 1: together 1/6 per minute: wait 3, ride (3 x 9 + 2 x 7) / 5
    assert!(close(minutes(times[1]), 3.0 + 41.0 / 5.0));
    // segments: line 1 (0, 1), line 2 (2, 3)
    assert!(close(flows.load[&0], 10.0));
    assert!(close(flows.load[&1], 10.0 + 3.0));
    assert!(close(flows.load[&2], 2.0) && !flows.load.contains_key(&3));
    assert!(close(flows.alightings[&2], 15.0) && flows.alightings.len() == 1);
    assert!(close(flows.boardings[&0], 10.0) && close(flows.boardings[&1], 5.0));
}

/// A stop where a line does not let passengers on or off is not used for
/// it.
#[test]
fn pickups_and_dropoffs_are_respected() {
    // line 1: 0-1-2, no alighting at 1; line 2: 1-3, fast. To 3: from 0
    // there is nothing (line 1 does not reach a stop of line 2)
    let mut one = line(&[0, 1, 2], 10.0, &[5.0, 5.0]);
    one.dropoffs[1] = false;
    let two = line(&[1, 3], 10.0, &[5.0]);
    let lines = lines_of(4, &[one.clone(), two.clone()], &[]);
    let (times, _) = solve(&lines, &model(0.5, 0.0, 3), &[(3, 0.0)], &[(0, 1.0)]);
    assert!(times[0].is_none());
    one.dropoffs[1] = true;
    let mut no_pickup = two;
    no_pickup.pickups[0] = false;
    let lines = lines_of(4, &[one, no_pickup], &[]);
    let (times, _) = solve(&lines, &model(0.5, 0.0, 3), &[(3, 0.0)], &[(0, 1.0)]);
    assert!(times[0].is_none());
}

// ---- brute force -----------------------------------------------------

/// A random network of `n_stops` stops: lines of 2 to 4 stops with
/// headways of 2 to 30 minutes and rides and dwells that are not whole,
/// some walks between stops, and the egress of one or two stops.
struct Random {
    n_stops: usize,
    lines: Vec<TestLine>,
    walks: Vec<(u32, u32, f64)>,
    egress: Vec<(u32, f64)>,
}

fn random(rng: &mut Rng, n_stops: usize, n_lines: usize, n_walks: usize) -> Random {
    let pick = |rng: &mut Rng, n: usize| (rng.unit() * n as f64) as usize;
    let mut lines = Vec::new();
    for _ in 0..n_lines {
        let len = 2 + pick(rng, 3.min(n_stops - 1));
        let mut stops: Vec<u32> = Vec::new();
        while stops.len() < len {
            let s = pick(rng, n_stops) as u32;
            // a line may come back to a stop, but not at once
            if stops.last() != Some(&s) {
                stops.push(s);
            }
        }
        let mut l = line(&stops, 1.0, &vec![0.0; len - 1]);
        l.headway = (2.0 + 28.0 * rng.unit()) * MIN;
        l.ride
            .iter_mut()
            .for_each(|r| *r = (1.0 + 14.0 * rng.unit()) * MIN);
        l.dwell.iter_mut().for_each(|d| *d = 90.0 * rng.unit());
        for i in 0..len {
            l.pickups[i] = rng.unit() < 0.9;
            l.dropoffs[i] = rng.unit() < 0.9;
        }
        lines.push(l);
    }
    let mut walks = Vec::new();
    while walks.len() < n_walks {
        let (a, b) = (pick(rng, n_stops) as u32, pick(rng, n_stops) as u32);
        if a != b && !walks.iter().any(|&(x, y, _)| (x, y) == (a, b)) {
            walks.push((a, b, (0.5 + 6.0 * rng.unit()) * MIN));
        }
    }
    let target = pick(rng, n_stops) as u32;
    let mut egress = vec![(target, 5.0 * MIN * rng.unit())];
    let other = pick(rng, n_stops) as u32;
    if other != target {
        egress.push((other, (2.0 + 8.0 * rng.unit()) * MIN));
    }
    Random {
        n_stops,
        lines,
        walks,
        egress,
    }
}

/// The states of the model, for the brute forces: `(layer, kind, index)`
/// with kind 0 on board a segment, 1 alighted at a stop, 2 boarding at a
/// stop.
type State = (usize, u8, usize);

/// The ways on of a state: `(next state or the destination, seconds,
/// frequency or 0 for a way without a wait)`.
fn ways(
    lines: &Lines,
    m: &Model,
    egress: &[(u32, f64)],
    s: State,
) -> Vec<(Option<State>, f64, f64)> {
    let (layer, kind, i) = s;
    let mut out = Vec::new();
    match kind {
        0 => {
            if lines.flags[i] & DROPOFF != 0 {
                out.push((Some((layer, 1, lines.to[i] as usize)), lines.ride[i], 0.0));
            }
            if i + 1 < lines.n_segments() && lines.flags[i + 1] & HAS_PREV != 0 {
                let t = lines.ride[i] + lines.dwell[i + 1];
                out.push((Some((layer, 0, i + 1)), t, 0.0));
            }
        }
        1 => {
            for &(stop, t) in egress {
                if stop as usize == i {
                    out.push((None, t, 0.0));
                }
            }
            if layer > 0 {
                out.push((Some((layer - 1, 2, i)), 0.0, 0.0));
                for to in 0..lines.n_stops {
                    for k in lines.walk_at[to]..lines.walk_at[to + 1] {
                        let (from, t) = lines.walk[k as usize];
                        if from as usize == i {
                            out.push((Some((layer - 1, 2, to)), t, 0.0));
                        }
                    }
                }
            }
        }
        _ => {
            for seg in 0..lines.n_segments() {
                if lines.from[seg] as usize == i && lines.flags[seg] & PICKUP != 0 {
                    out.push((Some((layer, 0, seg)), m.board, lines.freq[seg]));
                }
            }
        }
    }
    out
}

fn states(lines: &Lines, m: &Model) -> Vec<State> {
    let mut v = Vec::new();
    for layer in 0..m.max_rides {
        v.extend((0..lines.n_segments()).map(|i| (layer, 0, i)));
        v.extend((0..lines.n_stops).map(|i| (layer, 1, i)));
        v.extend((0..lines.n_stops).map(|i| (layer, 2, i)));
    }
    v
}

/// The expected time of a boarding state for the set `mask` of its ways.
fn combined(m: &Model, ways: &[(f64, f64)], mask: u32) -> f64 {
    let (mut f, mut sum) = (0.0, 0.0);
    for (k, &(x, freq)) in ways.iter().enumerate() {
        if mask >> k & 1 == 1 {
            f += freq;
            sum += freq * x;
        }
    }
    if f > 0.0 && sum.is_finite() {
        (m.wait_factor + sum) / f
    } else {
        f64::INFINITY
    }
}

/// The least expected times of all states by repeated substitution: each
/// state takes the best of its ways (a boarding state: the best of every
/// set of its lines) at the times of the round before, until nothing
/// changes. Also the choice of each state: the way, or the set.
fn fixed_point(
    lines: &Lines,
    m: &Model,
    egress: &[(u32, f64)],
) -> (BTreeMap<State, f64>, BTreeMap<State, u32>) {
    let all = states(lines, m);
    let mut u: BTreeMap<State, f64> = all.iter().map(|&s| (s, f64::INFINITY)).collect();
    let mut choice: BTreeMap<State, u32> = BTreeMap::new();
    for round in 0.. {
        assert!(round < 10_000, "the expected times do not settle");
        let mut changed = false;
        for &s in &all {
            let w = ways(lines, m, egress, s);
            let x: Vec<(f64, f64)> = w
                .iter()
                .map(|&(next, t, f)| (t + next.map_or(0.0, |n| u[&n]), f))
                .collect();
            let (mut best, mut pick) = (f64::INFINITY, 0u32);
            if s.1 == 2 {
                for mask in 1..(1u32 << x.len()) {
                    let t = combined(m, &x, mask);
                    if t < best - 1e-12 {
                        (best, pick) = (t, mask);
                    }
                }
            } else {
                for (k, &(t, _)) in x.iter().enumerate() {
                    if t < best {
                        (best, pick) = (t, k as u32);
                    }
                }
            }
            if best < u[&s] {
                u.insert(s, best);
                choice.insert(s, pick);
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    (u, choice)
}

/// The flows of `v` passengers who start at state `s` and follow
/// `choice`, pushed one state at a time (no order of states is used).
#[allow(clippy::too_many_arguments)]
fn push(
    lines: &Lines,
    m: &Model,
    egress: &[(u32, f64)],
    choice: &BTreeMap<State, u32>,
    s: State,
    v: f64,
    first: bool,
    flows: &mut Flows,
) {
    let w = ways(lines, m, egress, s);
    let pick = choice[&s];
    match s.1 {
        0 => {
            *flows.load.entry(s.2 as u32).or_insert(0.0) += v;
            let (next, ..) = w[pick as usize];
            let next = next.unwrap();
            if next.1 == 1 {
                *flows.alightings.entry(next.2 as u32).or_insert(0.0) += v;
            }
            push(lines, m, egress, choice, next, v, false, flows);
        }
        1 => {
            if let (Some(next), ..) = w[pick as usize] {
                push(lines, m, egress, choice, next, v, false, flows);
            }
        }
        _ => {
            let total: f64 = (0..w.len())
                .filter(|k| pick >> k & 1 == 1)
                .map(|k| w[k].2)
                .sum();
            for (k, &(next, _, f)) in w.iter().enumerate() {
                if pick >> k & 1 == 1 {
                    let share = v * f / total;
                    *flows.boardings.entry(s.2 as u32).or_insert(0.0) += share;
                    if first {
                        *flows.first.entry(s.2 as u32).or_insert(0.0) += share;
                    }
                    push(lines, m, egress, choice, next.unwrap(), share, false, flows);
                }
            }
        }
    }
}

/// On random networks, with one to three rides: the expected times of
/// every stop are those of the fixed point with every set of lines tried,
/// and the flows are those of its choices.
#[test]
fn random_networks_against_the_fixed_point_of_all_sets() {
    let mut rng = Rng(1989);
    let (mut compared, mut reached, mut shared) = (0, 0, 0);
    for case in 0..600 {
        let n_stops = 3 + case % 4;
        let net = random(&mut rng, n_stops, 3 + case % 5, case % 4);
        let lines = lines_of(net.n_stops, &net.lines, &net.walks);
        let m = model(
            if case % 3 == 0 { 1.0 } else { 0.5 },
            if case % 2 == 0 { 60.0 } else { 0.0 },
            1 + case % 3,
        );
        let (u, choice) = fixed_point(&lines, &m, &net.egress);
        let from: Vec<(u32, f64)> = (0..n_stops as u32).map(|s| (s, 1.0 + s as f64)).collect();
        let (times, flows) = solve(&lines, &m, &net.egress, &from);
        let mut want = Flows::default();
        for (&(s, v), t) in from.iter().zip(&times) {
            let state = (m.max_rides - 1, 2, s as usize);
            compared += 1;
            match t {
                Some([t, ..]) => {
                    assert!(
                        close(*t, u[&state]),
                        "case {case} stop {s}: {t} {}",
                        u[&state]
                    );
                    reached += 1;
                    if choice[&state].count_ones() > 1 {
                        shared += 1;
                    }
                    push(&lines, &m, &net.egress, &choice, state, v, true, &mut want);
                }
                None => assert!(u[&state].is_infinite(), "case {case} stop {s}"),
            }
        }
        flows.assert_close(&want, &format!("case {case}"));
    }
    eprintln!(
        "fixed point: {compared} stops compared, {reached} with a strategy, {shared} that share \
         their passengers among lines"
    );
    assert!(reached > 1000 && shared > 200);
}

/// The expected time of a state under a whole strategy (a choice for
/// every state: a set of lines, possibly empty, or a way), by following
/// it.
fn follow(
    lines: &Lines,
    m: &Model,
    egress: &[(u32, f64)],
    choice: &BTreeMap<State, u32>,
    s: State,
) -> f64 {
    let w = ways(lines, m, egress, s);
    let Some(&pick) = choice.get(&s) else {
        return f64::INFINITY;
    };
    let value = |k: usize| {
        let (next, t, _) = w[k];
        t + next.map_or(0.0, |n| follow(lines, m, egress, choice, n))
    };
    if s.1 == 2 {
        let x: Vec<(f64, f64)> = (0..w.len())
            .map(|k| {
                if pick >> k & 1 == 1 {
                    (value(k), w[k].2)
                } else {
                    (0.0, 0.0)
                }
            })
            .collect();
        combined(m, &x, pick)
    } else {
        value(pick as usize)
    }
}

/// On very small networks with one ride: every strategy is listed (every
/// set of lines at every stop times every choice of where to alight) and
/// followed; the least expected time is the one found, and no strategy
/// does better.
#[test]
fn every_strategy_listed_on_very_small_networks() {
    let mut rng = Rng(23);
    let (mut listed, mut checked) = (0u64, 0);
    for case in 0..60 {
        let net = random(&mut rng, 3 + case % 3, 4, 0);
        let lines = lines_of(net.n_stops, &net.lines, &[]);
        let m = model(0.5, if case % 2 == 0 { 60.0 } else { 0.0 }, 1);
        // the states with a choice and the number of their choices
        let all: Vec<(State, u32)> = states(&lines, &m)
            .into_iter()
            .filter_map(|s| {
                let n = ways(&lines, &m, &net.egress, s).len() as u32;
                (n > 0).then_some((s, if s.1 == 2 { 1 << n } else { n }))
            })
            .collect();
        let total: u64 = all.iter().map(|&(_, n)| u64::from(n)).product();
        assert!(total < 3_000_000, "case {case}: {total} strategies");
        let mut best = vec![f64::INFINITY; net.n_stops];
        let mut digits = vec![0u32; all.len()];
        loop {
            let choice: BTreeMap<State, u32> = all
                .iter()
                .zip(&digits)
                .map(|(&(s, _), &d)| (s, d))
                .collect();
            for (stop, b) in best.iter_mut().enumerate() {
                let t = follow(&lines, &m, &net.egress, &choice, (0, 2, stop));
                *b = b.min(t);
            }
            listed += 1;
            // the next strategy
            let mut k = 0;
            while k < digits.len() {
                digits[k] += 1;
                if digits[k] < all[k].1 {
                    break;
                }
                digits[k] = 0;
                k += 1;
            }
            if k == digits.len() {
                break;
            }
        }
        let from: Vec<(u32, f64)> = (0..net.n_stops as u32).map(|s| (s, 1.0)).collect();
        let (times, _) = solve(&lines, &m, &net.egress, &from);
        for (stop, t) in times.iter().enumerate() {
            match t {
                Some([t, ..]) => {
                    assert!(
                        close(*t, best[stop]),
                        "case {case} stop {stop}: {t} {}",
                        best[stop]
                    );
                    checked += 1;
                }
                None => assert!(best[stop].is_infinite(), "case {case} stop {stop}"),
            }
        }
    }
    eprintln!("{listed} strategies listed; {checked} stops with a strategy");
    assert!(checked > 60);
}

/// The components add up to the total, and the flows are conserved, on
/// larger random networks; the number of rides allowed never makes a
/// strategy worse.
#[test]
fn components_and_conservation_on_random_networks() {
    let mut rng = Rng(7);
    for case in 0..200 {
        let n_stops = 8 + case % 9;
        let net = random(&mut rng, n_stops, 6 + case % 10, 4 + case % 6);
        let lines = lines_of(net.n_stops, &net.lines, &net.walks);
        let from: Vec<(u32, f64)> = (0..n_stops as u32).map(|s| (s, 2.5)).collect();
        let mut before: Vec<f64> = vec![f64::INFINITY; n_stops];
        for rides in 1..=4 {
            let m = model(0.5, 60.0, rides);
            let (times, flows) = solve(&lines, &m, &net.egress, &from);
            let mut assigned = 0.0;
            let mut expected_rides = 0.0;
            for (s, t) in times.iter().enumerate() {
                let Some([t, wait, walk, n]) = *t else {
                    assert!(before[s].is_infinite());
                    continue;
                };
                assert!(t <= before[s] * (1.0 + 1e-12), "case {case}");
                before[s] = t;
                assert!(wait > 0.0 && walk >= 0.0 && n >= 1.0 && n <= rides as f64 + 1e-9);
                assert!(t - wait - walk > 0.0);
                assigned += 2.5;
                expected_rides += 2.5 * n;
            }
            let sum = |m: &BTreeMap<u32, f64>| m.values().sum::<f64>();
            assert!(close(sum(&flows.first), assigned), "case {case}");
            assert!(close(sum(&flows.boardings), expected_rides), "case {case}");
            assert!(close(sum(&flows.boardings), sum(&flows.alightings)));
        }
    }
}
