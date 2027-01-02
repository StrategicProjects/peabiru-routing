//! The path of a car over the streets, whatever search it came from: its
//! edges in order with the time and length of each, and where it meets its
//! two points.

use crate::itinerary::geom::{edge_line, line_length_raw, off_street_s, split_to_split_line, Line};
use crate::itinerary::{DirectRoute, DirectWay};
use crate::street::link::Split;
use crate::street::StreetNetwork;

/// One street edge of a [`StreetPath`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PathStep {
    /// The directed edge.
    pub(crate) edge: u32,
    /// Seconds on it, the turn from the edge before included.
    pub(crate) seconds: i32,
    /// Millimetres travelled along it.
    pub(crate) mm: i32,
}

/// A path along the streets from an origin to a destination: from the place
/// where the one meets the street to the place where the other does, without
/// the way between each point and its street.
///
/// The first and the last step are the parts travelled of the edges the
/// two points meet; a path with a single step runs along one edge from one
/// split to the other. A path is never empty.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct StreetPath {
    pub(crate) steps: Vec<PathStep>,
    pub(crate) origin: Split,
    pub(crate) destination: Split,
}

impl StreetPath {
    /// The path of a direct trip. Its seconds are those of
    /// [`DirectWay::seconds`] without the two stretches off the streets.
    pub(crate) fn of(way: &DirectWay) -> StreetPath {
        let router = &way.router;
        let (origin, destination) = (way.origin, way.destination);
        // the search starts with the walk to the street
        let walked = off_street_s(&origin, router.req.walk);
        let mut before = (walked, origin.distance_to_edge_mm);
        let steps = match &way.route {
            DirectRoute::Along(a) => vec![PathStep {
                edge: a.edge,
                seconds: a.dur - walked,
                mm: (destination.distance0_mm - origin.distance0_mm).abs(),
            }],
            DirectRoute::Search(last) => router
                .path(*last)
                .into_iter()
                .map(|id| {
                    let s = &router.states[id as usize];
                    let step = PathStep {
                        edge: s.back_edge as u32,
                        seconds: s.dur - before.0,
                        // (the search counts from the origin, and past
                        // 2,147 km goes on from the other end of the
                        // numbers: an edge has less, and comes out right)
                        mm: s.dist.wrapping_sub(before.1),
                    };
                    before = (s.dur, s.dist);
                    step
                })
                .collect(),
        };
        StreetPath {
            steps,
            origin,
            destination,
        }
    }

    pub(crate) fn edge(&self, step: usize) -> usize {
        self.steps[step].edge as usize
    }

    /// The line travelled along step `i`: the edge's, cut where the path
    /// joins or leaves the street.
    pub(crate) fn line(&self, net: &StreetNetwork, i: usize) -> Line {
        let (first, last) = (i == 0, i + 1 == self.steps.len());
        let (o, d) = (&self.origin, &self.destination);
        if first && last {
            return split_to_split_line(net, o, d);
        }
        let e = self.edge(i);
        let mut line = edge_line(net, e);
        // how many points of the line, in the order travelled, come before
        // a split
        let before = |s: &Split, n: usize| {
            let k = s.seg as usize + 1;
            if e % 2 == 0 {
                k
            } else {
                n - k
            }
        };
        let point = |s: &Split| [f64::from(s.fixed_lon) / 1e7, f64::from(s.fixed_lat) / 1e7];
        if first {
            let k = before(o, line.len());
            line.splice(..k, [point(o)]);
        }
        if last {
            let k = before(d, line.len());
            line.truncate(k);
            line.push(point(d));
        }
        line
    }

    /// Millimetres along the steps `from..to`.
    pub(crate) fn mm(&self, from: usize, to: usize) -> i64 {
        self.steps[from..to].iter().map(|s| i64::from(s.mm)).sum()
    }

    /// The steps the car is told of: without those, at either end, that
    /// take it less than `least` millimetres from where the path starts or
    /// ends. The longest step alone when nothing else would be left; never
    /// empty.
    pub(crate) fn driven(&self, least: i64) -> std::ops::Range<usize> {
        let n = self.steps.len();
        let (mut first, mut from_start) = (0, 0);
        for (k, step) in self.steps.iter().enumerate() {
            from_start += i64::from(step.mm);
            if from_start < least {
                first = k + 1;
            }
        }
        let (mut end, mut to_end) = (n, 0);
        for (k, step) in self.steps.iter().enumerate().rev() {
            to_end += i64::from(step.mm);
            if to_end < least {
                end = k;
            }
        }
        if first < end {
            return first..end;
        }
        let longest = (0..n).rev().max_by_key(|&k| self.steps[k].mm);
        let k = longest.expect("a path has steps");
        k..k + 1
    }

    /// Per junction `0..=steps.len()` of the path (0 the origin, then the
    /// end of each step), the seconds and the metres driven so far, the
    /// metres not rounded.
    pub(crate) fn progress(&self, lines: &[Line]) -> Vec<(i32, f64)> {
        let mut out = Vec::with_capacity(self.steps.len() + 1);
        out.push((0, 0.0));
        let mut seconds = 0;
        let mut metres = 0.0f64;
        for (step, line) in self.steps.iter().zip(lines) {
            seconds += step.seconds;
            // summed segment by segment from the start, as the length of the
            // whole line is
            for w in line.windows(2) {
                metres += line_length_raw(w);
            }
            out.push((seconds, metres));
        }
        out
    }
}
