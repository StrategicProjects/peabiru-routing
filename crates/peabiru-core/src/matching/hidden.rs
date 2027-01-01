//! The most likely drive behind a trace: a hidden Markov model over the
//! places of the streets near its points (Newson and Krumm 2009, "Hidden
//! Markov map matching through noise and sparseness",
//! doi:10.1145/1653771.1653818).
//!
//! The states of a point are the places near it, one for each direction a
//! car may drive there. A place costs the square of its distance from the
//! point; going from one to the next costs the difference between the
//! metres driven and those between the points, in a straight line or along
//! the points left out between them, on a scale that grows with the former.
//! The way between two places is the fastest one, with turn costs and turn
//! restrictions; when it is much longer than the straight line there is no
//! going from one to the other, and where no place can follow any other the
//! trace is in pieces. Noise makes a car seem to go back: a point a little
//! behind the one before, on the same edge or on those just driven, says that
//! the car had not come so far yet.

use super::places::{open_to_cars, Place, Seen};
use super::thresholds::*;
use crate::street::p2p::on_edges::{OnEdge, Reach};
use crate::street::p2p::{Req, Router};
use crate::street::{Mode, StreetNetwork};
use crate::{CancelToken, RouteError};

/// What the matching of a trace goes by.
#[derive(Debug, Clone, Copy)]
pub(super) struct Rules {
    /// Metres from a point to the streets it may be on.
    pub(super) radius: f64,
    /// The standard deviation of the points, metres.
    pub(super) accuracy: f64,
}

/// A piece of a trace on the streets.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Drive {
    /// The directed edges driven, in order; an edge driven twice is there
    /// twice.
    pub(super) edges: Vec<u32>,
    /// Where it starts on the first edge, the place of its first point, and
    /// where it ends on the last, that of its last. Points that noise puts
    /// before the one or after the other are held there.
    pub(super) start: Place,
    pub(super) end: Place,
    /// The points it covers, by their number in the trace from 0, and the
    /// place of each: the step of the drive it is on, and where.
    pub(super) first: usize,
    pub(super) places: Vec<(usize, Place)>,
}

impl Drive {
    pub(super) fn last(&self) -> usize {
        self.first + self.places.len() - 1
    }
}

/// A state of the model: a place driven through in a direction.
struct State {
    edge: u32,
    place: Place,
    at_mm: i32,
    /// Of the best way here, all of it.
    cost: f64,
    /// The state of the point before it comes from, and how.
    from: Option<(usize, Way)>,
    /// How far back the car is from the farthest it has been on that way.
    behind_mm: i32,
    /// The edges driven before this one, from the last, as far back as a
    /// point may be behind.
    trail: Vec<u32>,
}

/// How the car goes from a state to one of the next point.
#[derive(Debug, Clone)]
enum Way {
    /// It stays on the edge, or is a little behind on it.
    Stay,
    /// Through these edges, and onto that of the state.
    Through(Vec<u32>),
    /// It is a little behind, so many edges back: it had not come so far.
    Back(usize),
}

/// The points that say where the car goes, by their number: the first and
/// the last, and those far enough from the one before that the difference
/// is not their error alone. The others are placed on the drive afterwards.
fn voters(points: &[(f64, f64)], rules: &Rules) -> Vec<usize> {
    let mut out: Vec<usize> = Vec::new();
    for i in 0..points.len() {
        let far = |&j: &usize| metres(points[j], points[i]) >= VOTERS_APART * rules.accuracy;
        if out.last().map_or(true, far) || i + 1 == points.len() {
            out.push(i);
        }
    }
    out
}

pub(super) fn metres(a: (f64, f64), b: (f64, f64)) -> f64 {
    crate::fastmath_trig::haversine_m(a.0, a.1, b.0, b.1)
}

/// The metres between a voter and the next, the middle one of them all in
/// order of length.
fn usual_step(points: &[(f64, f64)], voters: &[usize]) -> f64 {
    let step = |w: &[usize]| metres(points[w[0]], points[w[1]]);
    let mut steps: Vec<f64> = voters.windows(2).map(step).collect();
    steps.sort_by(f64::total_cmp);
    steps.get(steps.len() / 2).copied().unwrap_or(0.0)
}

/// The states of a point, none of which comes from anywhere.
fn states(
    net: &StreetNetwork,
    point: (f64, f64),
    rules: &Rules,
    scratch: &mut Vec<u32>,
) -> Vec<State> {
    let apart = PLACES_APART * rules.accuracy;
    let places = Seen::new(point).within(net, rules.radius, apart, MOST_PLACES, scratch);
    let mut out = Vec::with_capacity(2 * places.len());
    for place in places {
        let z = place.off_m / rules.accuracy;
        for edge in [2 * place.pair, 2 * place.pair + 1] {
            if open_to_cars(net, edge as usize) {
                let at_mm = place.at_mm(net, edge);
                out.push(State {
                    edge,
                    place,
                    at_mm,
                    cost: 0.5 * z * z,
                    from: None,
                    behind_mm: 0,
                    trail: Vec::new(),
                });
            }
        }
    }
    out
}

/// The best way from the states of a point to those of the next, `straight`
/// metres away and `along` metres by the points between the two; `usual` is
/// [`usual_step`]. Whether any of these can be reached; those that cannot have
/// an infinite cost.
fn step(
    net: &StreetNetwork,
    before: &[State],
    now: &mut [State],
    straight: f64,
    along: f64,
    usual: f64,
    rules: &Rules,
) -> bool {
    let scale = rules.accuracy * SCALE_ACCURACY + straight.max(usual) * SCALE_STRAIGHT;
    // a line that turns between the two is as long as the drive: the metres
    // along it are as good, but for those that noise adds to them
    let cost = |driven: f64| {
        let turning = (driven - along).abs() + ALONG * (along - straight);
        (driven - straight).abs().min(turning) / scale
    };
    let back_mm = (BACKWARDS * rules.accuracy * 1000.0) as i32;
    let longest = LONGEST_TIMES * straight.max(usual) + LONGEST_MORE_M;
    let reach = Reach {
        limit_mm: (longest.min(LONGEST_M) * 1000.0) as i32,
        far: straight > FAR_M,
    };
    let length = |e: u32| net.pair_length_mm[e as usize / 2];
    // without the cost of the place itself, added at the end
    let mut best: Vec<Best> = now.iter().map(|_| Best::default()).collect();
    for (i, a) in before.iter().enumerate() {
        if a.cost.is_infinite() {
            continue;
        }
        let mut round = Vec::new();
        for (j, b) in now.iter().enumerate() {
            // ahead on the edge, or behind on it or on those before it
            let (way, mm) = if a.edge == b.edge {
                (Way::Stay, b.at_mm - a.at_mm)
            } else if let Some(k) = a.trail.iter().position(|&e| e == b.edge) {
                let between: i64 = a.trail[..k].iter().map(|&e| i64::from(length(e))).sum();
                let back = i64::from(a.at_mm) + between + i64::from(length(b.edge) - b.at_mm);
                (
                    Way::Back(k + 1),
                    -(back.min(i64::from(i32::MAX / 2)) as i32),
                )
            } else {
                round.push(j);
                continue;
            };
            let behind_mm = (a.behind_mm - mm).max(0);
            if mm < 0 && behind_mm > back_mm {
                round.push(j);
                continue;
            }
            let driven = f64::from(mm) / 1000.0;
            let total = a.cost + cost(driven);
            if driven <= longest && total < best[j].cost {
                best[j] = Best {
                    cost: total,
                    from: Some((i, way)),
                    behind_mm,
                };
            }
        }
        if round.is_empty() || straight > LONGEST_M {
            continue;
        }
        let to: Vec<OnEdge> = round
            .iter()
            .map(|&j| OnEdge {
                edge: now[j].edge,
                at_mm: now[j].at_mm,
            })
            .collect();
        let from = OnEdge {
            edge: a.edge,
            at_mm: a.at_mm,
        };
        let mut router = Router::new(net, Mode::Car, Req::new(3.6, 12.0, 2), false);
        for (onto, &j) in router.route_onto(from, &to, reach).iter().zip(&round) {
            let Some(onto) = onto else { continue };
            let total = a.cost + cost(f64::from(onto.mm) / 1000.0);
            if total >= best[j].cost {
                continue;
            }
            let edges = router.edges_to(onto.state);
            let mut turned = 0;
            let mut last = a.edge;
            for &e in edges.iter().chain([&now[j].edge]) {
                turned += u32::from(e == last ^ 1);
                last = e;
            }
            let total = total + f64::from(turned) * TURNING_ROUND;
            if total < best[j].cost {
                best[j] = Best {
                    cost: total,
                    from: Some((i, Way::Through(edges))),
                    behind_mm: (a.behind_mm - onto.mm).max(0),
                };
            }
        }
    }
    let mut any = false;
    for (s, best) in now.iter_mut().zip(best) {
        if let Some((i, way)) = &best.from {
            any = true;
            s.trail = before[*i].trail_after(way, back_mm, length);
        }
        s.cost += best.cost;
        s.from = best.from;
        s.behind_mm = best.behind_mm;
    }
    any
}

/// The best way found to a state.
struct Best {
    cost: f64,
    from: Option<(usize, Way)>,
    behind_mm: i32,
}

impl Default for Best {
    fn default() -> Best {
        Best {
            cost: f64::INFINITY,
            from: None,
            behind_mm: 0,
        }
    }
}

impl State {
    /// The trail of a state this one goes to, as far back as `most_mm`.
    fn trail_after(&self, way: &Way, most_mm: i32, length: impl Fn(u32) -> i32) -> Vec<u32> {
        let between = match way {
            Way::Stay => return self.trail.clone(),
            Way::Back(k) => return self.trail[*k..].to_vec(),
            Way::Through(edges) => edges.iter().rev(),
        };
        let mut left = most_mm;
        let edges = between.chain([&self.edge]).chain(&self.trail);
        let near = |e: &&u32| {
            let is_near = left > 0;
            left = left.saturating_sub(length(**e));
            is_near
        };
        edges.take_while(near).copied().collect()
    }
}

/// The pieces of the trace on the streets, in order.
pub(super) fn drives(
    net: &StreetNetwork,
    points: &[(f64, f64)],
    rules: &Rules,
    cancel: &CancelToken,
) -> Result<Vec<Drive>, RouteError> {
    let voters = voters(points, rules);
    let usual = usual_step(points, &voters);
    let mut scratch = Vec::new();
    let mut out = Vec::new();
    // the columns of the piece at hand, and the first voter of it
    let mut piece: Vec<Vec<State>> = Vec::new();
    let mut start = 0;
    for (k, &i) in voters.iter().enumerate() {
        cancel.check()?;
        let mut now = states(net, points[i], rules, &mut scratch);
        if let Some(before) = piece.last() {
            let straight = metres(points[voters[k - 1]], points[i]);
            let along = (voters[k - 1]..i)
                .map(|j| metres(points[j], points[j + 1]))
                .sum();
            if now.is_empty() || !step(net, before, &mut now, straight, along, usual, rules) {
                let voters = &voters[start..k];
                out.extend(drive(net, points, voters, &piece, rules));
                piece.clear();
                // the point starts a piece of its own
                now = states(net, points[i], rules, &mut scratch);
            }
        }
        if !now.is_empty() {
            if piece.is_empty() {
                start = k;
            }
            piece.push(now);
        }
    }
    if !piece.is_empty() {
        out.extend(drive(net, points, &voters[start..], &piece, rules));
    }
    Ok(out)
}

/// The drive of a piece, whose columns are of these voters; `None` when it
/// is no drive: a single point, or points that go somewhere while the car
/// hardly moves or seems to go back, as a path that crosses a street or
/// goes against the only way of one.
fn drive(
    net: &StreetNetwork,
    points: &[(f64, f64)],
    voters: &[usize],
    piece: &[Vec<State>],
    rules: &Rules,
) -> Option<Drive> {
    if piece.len() < 2 {
        return None;
    }
    // the states of the best way, from the last
    let last = piece.last()?;
    let mut at = (0..last.len()).reduce(|a, b| if last[b].cost < last[a].cost { b } else { a })?;
    let mut way: Vec<&State> = Vec::with_capacity(piece.len());
    for column in piece.iter().rev() {
        way.push(&column[at]);
        at = column[at].from.as_ref().map_or(0, |f| f.0);
    }
    way.reverse();

    let mut edges = vec![way[0].edge];
    let mut places: Vec<(usize, Place)> = vec![(0, way[0].place)];
    let mut kept: Vec<usize> = vec![voters[0]];
    for (s, &voter) in way[1..].iter().zip(&voters[1..]) {
        match s.from.as_ref().map(|f| &f.1) {
            Some(Way::Through(between)) => {
                edges.extend(between);
                edges.push(s.edge);
            }
            Some(Way::Back(k)) => {
                edges.truncate(edges.len() - k);
                // those farther on find their place again below
                while places.last().is_some_and(|p| p.0 >= edges.len()) {
                    places.pop();
                    kept.pop();
                }
            }
            Some(Way::Stay) | None => {}
        }
        places.push((edges.len() - 1, s.place));
        kept.push(voter);
    }
    let voters = &kept[..];
    let mut drive = Drive {
        start: places[0].1,
        end: places[places.len() - 1].1,
        edges,
        first: voters[0],
        places: Vec::new(),
    };
    drive.trim(net, points, voters, &mut places);
    drive.hold(net, points, voters, &mut places);

    let start = points[voters[0]];
    let away = voters.iter().map(|&i| metres(start, points[i]));
    let covered = away.fold(0.0, f64::max);
    if covered >= CROSSING * rules.accuracy && drive.metres(net) < covered / 2.0 {
        return None;
    }

    // the points between the voters, on what is driven between them or, when
    // that is nearer, a little before or after it
    let slack = (BACKWARDS * rules.accuracy * 1000.0) as i32;
    for (w, v) in voters.windows(2).zip(places.windows(2)) {
        drive.places.push(v[0]);
        if w[0] + 1 == w[1] {
            continue;
        }
        let around = drive.around(net, v[0], v[1], slack);
        for &point in &points[w[0] + 1..w[1]] {
            let seen = Seen::new(point);
            let mut best: Option<(usize, Place)> = None;
            for &(step, from, to, between) in &around {
                let place = seen.nearest_on(net, drive.edges[step], from, to);
                let least = place.off_m + if between { 0.0 } else { ASIDE_M };
                if best.map_or(true, |b| least < b.1.off_m) {
                    best = Some((step, place));
                }
            }
            drive.places.extend(best);
        }
    }
    drive.places.extend(places.last());
    Some(drive)
}

impl Drive {
    /// Millimetres along the edge of a step where the car comes onto it and
    /// where it leaves it.
    fn part(&self, net: &StreetNetwork, step: usize) -> (i32, i32) {
        let length = net.pair_length_mm[self.edges[step] as usize / 2];
        let last = step + 1 == self.edges.len();
        let (from_mm, to_mm) = self.ends_mm(net);
        (
            if step == 0 { from_mm } else { 0 },
            if last { to_mm } else { length },
        )
    }

    /// The parts of the drive the points between two voters may be on: the
    /// step, from where to where on its edge, and whether it is of those
    /// between the two, which come first; the others are up to `slack`
    /// millimetres before the first voter or after the second.
    fn around(
        &self,
        net: &StreetNetwork,
        first: (usize, Place),
        last: (usize, Place),
        slack: i32,
    ) -> Vec<(usize, i32, i32, bool)> {
        let mut out = Vec::new();
        for step in first.0..=last.0 {
            let (mut from, mut to) = self.part(net, step);
            if step == first.0 {
                let at = first.1.at_mm(net, self.edges[step]);
                from = from.max(at.saturating_sub(slack));
            }
            if step == last.0 {
                let at = last.1.at_mm(net, self.edges[step]);
                to = to.min(at.saturating_add(slack));
            }
            out.push((step, from, to.max(from), true));
        }
        let mut left = slack - first.1.at_mm(net, self.edges[first.0]);
        for step in (0..first.0).rev() {
            if left <= 0 {
                break;
            }
            let (from, to) = self.part(net, step);
            out.push((step, from.max(to.saturating_sub(left)), to, false));
            left = left.saturating_sub(to - from);
        }
        let length = |step: usize| net.pair_length_mm[self.edges[step] as usize / 2];
        let mut left = slack - (length(last.0) - last.1.at_mm(net, self.edges[last.0]));
        for step in last.0 + 1..self.edges.len() {
            if left <= 0 {
                break;
            }
            let (from, to) = self.part(net, step);
            out.push((step, from, to.min(from.saturating_add(left)), false));
            left = left.saturating_sub(to - from);
        }
        out
    }

    /// Millimetres along the first edge where it starts and along the last
    /// where it ends.
    pub(super) fn ends_mm(&self, net: &StreetNetwork) -> (i32, i32) {
        let last = self.edges[self.edges.len() - 1];
        (
            self.start.at_mm(net, self.edges[0]),
            self.end.at_mm(net, last),
        )
    }

    fn metres(&self, net: &StreetNetwork) -> f64 {
        let mm = |step| {
            let (from, to) = self.part(net, step);
            i64::from(to - from)
        };
        (0..self.edges.len()).map(mm).sum::<i64>() as f64 / 1000.0
    }

    /// Leave out the streets at the two ends that the car hardly touches: a
    /// point at a junction is on all the streets that meet there.
    fn trim(
        &mut self,
        net: &StreetNetwork,
        points: &[(f64, f64)],
        voters: &[usize],
        places: &mut [(usize, Place)],
    ) {
        let n = self.edges.len();
        let length = |e: u32| net.pair_length_mm[e as usize / 2];
        // a street driven whole is no matter how short
        let touched = |mm: i32, e: u32| mm < length(e) && mm < TOUCH_MM;
        let ends = [voters[0], voters[voters.len() - 1]].map(|i| Seen::new(points[i]));
        let (from_mm, to_mm) = self.ends_mm(net);
        let mut first = 0;
        let mut left = length(self.edges[0]) - from_mm;
        while first + 1 < n && touched(left, self.edges[first]) {
            first += 1;
            let e = self.edges[first];
            self.start = ends[0].nearest_on(net, e, 0, 0);
            left = length(e);
        }
        let mut end = n;
        let mut on_last = to_mm;
        while end > first + 1 && touched(on_last, self.edges[end - 1]) {
            end -= 1;
            on_last = length(self.edges[end - 1]);
            self.end = ends[1].nearest_on(net, self.edges[end - 1], on_last, on_last);
        }
        self.edges.truncate(end);
        self.edges.drain(..first);
        for (place, &i) in places.iter_mut().zip(voters) {
            let seen = Seen::new(points[i]);
            if place.0 < first {
                let e = self.edges[0];
                *place = (first, seen.nearest_on(net, e, 0, 0));
            } else if place.0 >= end {
                let e = self.edges[self.edges.len() - 1];
                *place = (end - 1, seen.nearest_on(net, e, length(e), length(e)));
            }
            place.0 -= first;
        }
    }

    /// Put the places before the start at the start and those after the end
    /// at the end. On a single edge the last point may be behind the first: the
    /// car has not moved, then, and all of them are where it started.
    fn hold(
        &mut self,
        net: &StreetNetwork,
        points: &[(f64, f64)],
        voters: &[usize],
        places: &mut [(usize, Place)],
    ) {
        let last = self.edges.len() - 1;
        let (from_mm, to_mm) = self.ends_mm(net);
        if last == 0 && to_mm < from_mm {
            self.end = self.start;
        }
        let (from_mm, to_mm) = self.ends_mm(net);
        for (place, &i) in places.iter_mut().zip(voters) {
            let at_mm = place.1.at_mm(net, self.edges[place.0]);
            if place.0 == 0 && at_mm < from_mm {
                place.1 = self.start.seen_from(points[i]);
            } else if place.0 == last && at_mm > to_mm {
                place.1 = self.end.seen_from(points[i]);
            }
        }
    }
}
