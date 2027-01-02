//! What junctions close to each other make together, and the changes of
//! name: the list of [`super::classify::maneuvers`] made shorter, and the
//! new names added. No junction gets a maneuver it did not have but for a
//! new name, so the metres and seconds between maneuvers only move from
//! one to the one before.

use super::classify::{by_angle, turn, Told};
use super::junction::Streets;
use super::path::StreetPath;
use super::thresholds::*;
use super::{ManeuverModifier as Modifier, ManeuverType as Type};

/// The side a maneuver goes to: 1 right, -1 left, 0 neither.
fn side(t: &Told) -> i32 {
    match t.modifier {
        Some(Modifier::SlightRight | Modifier::Right | Modifier::SharpRight) => 1,
        Some(Modifier::SlightLeft | Modifier::Left | Modifier::SharpLeft) => -1,
        _ => 0,
    }
}

/// Whether it is a turn to one side.
fn is_turn(t: &Told) -> bool {
    matches!(t.kind, Type::Turn | Type::Continue | Type::EndOfRoad) && side(t) != 0
}

/// What becomes of a maneuver and the one after it.
enum Together {
    /// They stay two.
    Apart,
    /// One maneuver.
    One(Told),
    /// Nothing is told.
    Nothing,
}

struct Collapse<'a> {
    streets: &'a Streets<'a>,
    path: &'a StreetPath,
}

impl Collapse<'_> {
    /// Degrees that a car turns from the street before junction `at` to step
    /// `onto`, positive to the right: at the junctions and along the streets
    /// between them, all added up. Beyond 180 it has turned past the way
    /// back: what the two streets make with each other is as much a turn to
    /// the one side as to the other, and this says which it was.
    fn turned(&self, at: usize, onto: usize) -> i32 {
        let e = |step: usize| self.path.edge(step);
        let junctions = (at..=onto).map(|i| self.streets.angle(e(i - 1), e(i)));
        let between = (at..onto).map(|i| self.streets.bend(e(i)));
        junctions.sum::<i32>() + between.sum::<i32>()
    }

    fn same_street(&self, at: usize, onto: usize) -> bool {
        self.streets
            .same_street(self.path.edge(at - 1), self.path.edge(onto))
    }

    /// `first` made to go as far as step `onto`, as one turn; nothing when
    /// it goes straight on along the same street. They stay apart when the
    /// car turns too far for one: round, and on.
    fn one_turn(&self, first: &Told, onto: usize) -> Together {
        let angle = self.turned(first.at, onto);
        let same = self.same_street(first.at, onto);
        if angle.abs() > UTURN_MAX {
            return Together::Apart;
        }
        if same && angle.abs() <= OBVIOUS_MAX {
            return Together::Nothing;
        }
        Together::One(Told {
            kind: turn(same),
            modifier: Some(by_angle(angle)),
            onto,
            named: onto,
            ..*first
        })
    }

    /// The step on which a slip lane taken at `first` has ended: the first
    /// street after a stretch of ramp, or the first with a name after one
    /// without, when the stretch is short.
    fn slip_lane_end(&self, first: &Told) -> Option<usize> {
        let lane = self.path.edge(first.onto);
        let is_lane = |e: usize| {
            if self.streets.is_link(lane) {
                self.streets.is_link(e)
            } else {
                self.streets.is_unnamed(e) && !self.streets.is_link(e)
            }
        };
        if !is_lane(lane) {
            return None;
        }
        let mut mm = 0;
        for (i, step) in self.path.steps.iter().enumerate().skip(first.onto) {
            let e = step.edge as usize;
            if !is_lane(e) {
                return (!self.streets.is_link(e) && !self.streets.is_ring(e)).then_some(i);
            }
            mm += i64::from(step.mm);
            if mm >= SLIP_LANE_MM {
                break;
            }
        }
        None
    }

    /// `first` as a slip lane taken to its end, and whether `next`, the
    /// maneuver after it, goes with it: nothing may be told on the way, and
    /// at the end nothing either or a turn that goes on to the same side,
    /// not a large one where the street can be taken the other way too.
    fn slip_lane(&self, first: &Told, next: Option<&Told>) -> Option<(Together, bool)> {
        if !is_turn(first) && !matches!(first.kind, Type::OnRamp | Type::OffRamp) {
            return None;
        }
        let end = self.slip_lane_end(first)?;
        let with_next = match next {
            Some(n) if n.at < end => return None,
            Some(n) if n.at == end => {
                let (lane, street) = (self.path.edge(end - 1), self.path.edge(end));
                let goes_on = self.streets.angle(lane, street).abs() <= SLIP_LANE_END_MAX
                    || self.streets.alternatives(lane, street).next().is_none();
                if !(is_turn(n) && goes_on && side(n) == side(first)) {
                    return None;
                }
                true
            }
            _ => false,
        };
        match self.one_turn(first, end) {
            Together::Apart => None,
            one => Some((one, with_next)),
        }
    }

    /// Two maneuvers one after the other.
    fn together(&self, first: &Told, next: &Told) -> Together {
        if !is_turn(first) || !is_turn(next) {
            return Together::Apart;
        }
        if self.path.mm(first.onto, next.at) >= ONE_JUNCTION_MM {
            return Together::Apart;
        }
        let turned = self.turned(first.at, next.onto);
        if side(first) != side(next) {
            return if turned.abs() <= STAGGERED_MAX {
                Together::Nothing
            } else {
                Together::Apart
            };
        }
        // the whole turn, to the side of the two: less than nothing when
        // they only say on which side of another way the car keeps
        let whole = turned * side(first);
        let divided = (DIVIDED_MIN..=DIVIDED_MAX).contains(&whole);
        if divided || (SHARP_MAX + 1..=UTURN_MAX).contains(&whole) {
            return self.one_turn(first, next.onto);
        }
        Together::Apart
    }
}

/// The maneuvers of the path with those of one junction made one.
pub(super) fn junctions(streets: &Streets, path: &StreetPath, told: Vec<Told>) -> Vec<Told> {
    let c = Collapse { streets, path };
    let mut out: Vec<Told> = Vec::with_capacity(told.len());
    let mut rest = told.into_iter().peekable();
    'next: while let Some(mut now) = rest.next() {
        loop {
            let next = rest.peek();
            let (together, with_next) = c
                .slip_lane(&now, next)
                .or_else(|| next.map(|n| (c.together(&now, n), true)))
                .unwrap_or((Together::Apart, false));
            if matches!(together, Together::Apart) {
                break;
            }
            if with_next {
                rest.next();
            }
            match together {
                Together::One(one) => now = one,
                _ => continue 'next,
            }
        }
        out.push(now);
    }
    out
}

/// The new names of the streets followed between the maneuvers `told`, put
/// among them: where the street changes, both its name and its number, at
/// a junction with no maneuver, and is then followed far enough.
pub(super) fn new_names(streets: &Streets, path: &StreetPath, told: Vec<Told>) -> Vec<Told> {
    let n = path.steps.len();
    let mut out: Vec<Told> = Vec::with_capacity(told.len());
    let mut told = told.into_iter().peekable();
    // the last edge of the street the driver was told
    let mut known = path.edge(0);
    let mut i = 0;
    while i < n {
        if let Some(t) = told.next_if(|t| t.at == i) {
            known = path.edge(t.named);
            // what a maneuver takes in has no names of its own
            i = t.onto.max(i);
            out.push(t);
            i += 1;
            continue;
        }
        let e = path.edge(i);
        if streets.same_street(known, e) {
            known = e;
        } else if i > 0 && !streets.is_unnamed(e) && !streets.is_ring(e) {
            let end = told.peek().map_or(n, |t| t.at);
            let mut last = e;
            let mut to = i + 1;
            while to < end && streets.same_street(last, path.edge(to)) {
                last = path.edge(to);
                to += 1;
            }
            if path.mm(i, to) >= NEW_NAME_MIN_MM {
                known = e;
                out.push(Told {
                    kind: Type::NewName,
                    modifier: Some(by_angle(streets.angle(path.edge(i - 1), e))),
                    exit: None,
                    at: i,
                    onto: i,
                    named: i,
                });
            }
        }
        i += 1;
    }
    debug_assert!(out.windows(2).all(|w| w[0].at < w[1].at));
    out
}
