//! The path of a car over the streets, whatever search it came from: its
//! edges in order with the time and length of each, and where it meets its
//! two points.

use crate::itinerary::geom::{
    edge_line, line_length_raw, off_street_m, off_street_s, split_to_split_line, Line,
};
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

/// An end of a [`StreetPath`]: a point and where it meets the street.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct PathEnd {
    pub(crate) split: Split,
    /// The stretch between the point and the street: seconds on foot, and
    /// metres.
    pub(crate) off_street_s: i32,
    pub(crate) off_street_m: f64,
}

/// A path along the streets from an origin to a destination.
///
/// The first and the last step are the parts travelled of the edges the
/// two points meet; a path with a single step runs along one edge from one
/// split to the other. A path is never empty.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct StreetPath {
    pub(crate) steps: Vec<PathStep>,
    pub(crate) origin: PathEnd,
    pub(crate) destination: PathEnd,
}

impl StreetPath {
    /// The path of a direct trip between the points `o` and `d`
    /// (`(lat, lon)`). Its seconds, those off the street included, are
    /// [`DirectWay::seconds`].
    pub(crate) fn of(way: &DirectWay, o: (f64, f64), d: (f64, f64)) -> StreetPath {
        let router = &way.router;
        let end = |split: Split, point| PathEnd {
            split,
            off_street_s: off_street_s(&split, router.req.walk),
            off_street_m: off_street_m(&split, point),
        };
        let (origin, destination) = (end(way.origin, o), end(way.destination, d));
        // the search starts with the walk to the street
        let mut before = (origin.off_street_s, origin.split.distance_to_edge_mm);
        let steps = match &way.route {
            DirectRoute::Along(a) => vec![PathStep {
                edge: a.edge,
                seconds: a.dur - origin.off_street_s,
                mm: (destination.split.distance0_mm - origin.split.distance0_mm).abs(),
            }],
            DirectRoute::Search(last) => router
                .path(*last)
                .into_iter()
                .map(|id| {
                    let s = &router.states[id as usize];
                    let step = PathStep {
                        edge: s.back_edge as u32,
                        seconds: s.dur - before.0,
                        mm: s.dist - before.1,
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
        let (o, d) = (&self.origin.split, &self.destination.split);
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

    /// Per junction `0..=steps.len()` of the path (0 the origin, then the
    /// end of each step), the seconds and the metres from the origin, not
    /// rounded, those off the streets included.
    pub(crate) fn progress(&self, lines: &[Line]) -> Vec<(i32, f64)> {
        let n = self.steps.len();
        let mut out = Vec::with_capacity(n + 1);
        out.push((0, 0.0));
        let mut seconds = self.origin.off_street_s;
        let mut metres = 0.0f64;
        for (i, (step, line)) in self.steps.iter().zip(lines).enumerate() {
            seconds += step.seconds;
            // summed segment by segment from the start, as the length of the
            // whole line is
            for w in line.windows(2) {
                metres += line_length_raw(w);
            }
            let mut at = (seconds, metres + self.origin.off_street_m);
            if i + 1 == n {
                at.0 += self.destination.off_street_s;
                at.1 += self.destination.off_street_m;
            }
            out.push(at);
        }
        out
    }
}
