//! What a driver is told at each junction of a path, one at a time: the
//! rules, first that applies. What two junctions close to each other make
//! together, and the changes of name, come after, in [`super::collapse`].

use super::junction::{fold, Junction, Streets, WayOn};
use super::path::StreetPath;
use super::thresholds::*;
use super::{ManeuverModifier as Modifier, ManeuverType as Type};

/// A maneuver while the list is being made: where it is on the path, and
/// what is told there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Told {
    pub(super) kind: Type,
    pub(super) modifier: Option<Modifier>,
    /// Of a roundabout.
    pub(super) exit: Option<u32>,
    /// The junction it happens at: the end of step `at - 1`, the start of
    /// step `at` (0 for the origin).
    pub(super) at: usize,
    /// The step it is done with: `at`, or a later one when the maneuver
    /// takes more than one junction.
    pub(super) onto: usize,
    /// The step whose street is named: `onto`, or that after the ring for a
    /// roundabout.
    pub(super) named: usize,
}

/// The modifier of a turn by its angle alone.
pub(super) fn by_angle(angle: i32) -> Modifier {
    let right = angle > 0;
    let side = |r, l| if right { r } else { l };
    match angle.abs() {
        0..=STRAIGHT_MAX => Modifier::Straight,
        a if a <= SLIGHT_MAX => side(Modifier::SlightRight, Modifier::SlightLeft),
        a if a <= PLAIN_MAX => side(Modifier::Right, Modifier::Left),
        a if a <= SHARP_MAX => side(Modifier::SharpRight, Modifier::SharpLeft),
        _ => Modifier::Uturn,
    }
}

/// The side of the way taken from the other way ahead nearest to straight
/// on, by their angles: `slight right` or `slight left`; `straight` when no
/// other goes ahead, or it lies the same way.
fn beside(j: &Junction) -> Modifier {
    let others = j.others.iter().filter(|w| w.is_ahead());
    let Some(other) = others.min_by_key(|w| (w.angle.abs(), w.angle)) else {
        return Modifier::Straight;
    };
    match j.taken.angle.cmp(&other.angle) {
        std::cmp::Ordering::Greater => Modifier::SlightRight,
        std::cmp::Ordering::Less => Modifier::SlightLeft,
        std::cmp::Ordering::Equal => Modifier::Straight,
    }
}

/// The modifier of a way that is not the obvious one: by its angle, or by
/// its side when that says straight on and another way goes ahead too.
fn by_angle_or_side(j: &Junction) -> Modifier {
    match by_angle(j.taken.angle) {
        Modifier::Straight => beside(j),
        m => m,
    }
}

/// Whether `way` is what a driver takes for the way on, the other ways of
/// the junction being `others`: nearly straight, with none of its own
/// priority beside it and none of a higher one that a driver could follow
/// instead. A street of higher priority that only crosses is no such way:
/// one that does not go ahead, unless it is the street the car comes by and
/// `way` is not.
fn obvious<'a>(way: &WayOn, mut others: impl Iterator<Item = &'a WayOn>) -> bool {
    way.angle.abs() <= OBVIOUS_MAX
        && others.all(|o| match o.priority.cmp(&way.priority) {
            std::cmp::Ordering::Less => true,
            std::cmp::Ordering::Equal => fold(o.angle - way.angle).abs() >= OBVIOUS_GAP,
            std::cmp::Ordering::Greater => !o.is_ahead() && (way.same_street || !o.same_street),
        })
}

/// Whether the ways of the junction are the two of a fork: the one taken
/// and one other alone go ahead, both of the same priority and neither
/// the obvious way.
fn is_fork(j: &Junction) -> bool {
    let mut others = j.others.iter().filter(|w| w.is_ahead());
    let (Some(other), None) = (others.next(), others.next()) else {
        return false;
    };
    j.taken.is_ahead()
        && other.priority == j.taken.priority
        && !obvious(&j.taken, j.others.iter())
        && !obvious(
            other,
            j.others
                .iter()
                .filter(|w| !std::ptr::eq(*w, other))
                .chain([&j.taken]),
        )
}

/// Whether a ramp splits where the way taken, a ramp too, is not the
/// obvious one: another goes ahead beside it.
fn ramp_splits(j: &Junction) -> bool {
    j.taken.is_ahead()
        && j.others.iter().any(WayOn::is_ahead)
        && !obvious(&j.taken, j.others.iter())
}

/// A turn, or `continue` when it stays on the same street.
pub(super) fn turn(same_street: bool) -> Type {
    if same_street {
        Type::Continue
    } else {
        Type::Turn
    }
}

/// What is told where a car goes from edge `a` onto edge `b`, neither of
/// them of a roundabout; `None` for nothing.
pub(super) fn at_junction(streets: &Streets, a: usize, b: usize) -> Option<(Type, Modifier)> {
    // the way back along the same street, wherever it is
    if b == a ^ 1 {
        return Some((Type::Continue, Modifier::Uturn));
    }
    let j = streets.junction(a, b);
    let angle = j.taken.angle;
    let (from_link, onto_link) = (streets.is_link(a), streets.is_link(b));
    // a ramp that joins a road has no other way on, and is told
    if from_link && streets.is_expressway(b) && angle.abs() <= MERGE_MAX {
        if let Some(road) = streets.joined_road(a, b) {
            // the ramp comes in by the right of the road when it heads
            // more to the left than the road, and the car moves left
            let heading = match fold(streets.net.out_angle(a) - streets.net.out_angle(road)) {
                0 => angle,
                h => h,
            };
            let modifier = match heading.signum() {
                -1 => Modifier::SlightLeft,
                1 => Modifier::SlightRight,
                _ => Modifier::Straight,
            };
            return Some((Type::Merge, modifier));
        }
    }
    if j.others.is_empty() {
        return None;
    }
    if by_angle(angle) == Modifier::Uturn {
        return Some((turn(streets.same_street(a, b)), Modifier::Uturn));
    }
    match (from_link, onto_link) {
        (false, true) => {
            let kind = if streets.is_expressway(a) {
                Type::OffRamp
            } else {
                Type::OnRamp
            };
            return Some((kind, by_angle_or_side(&j)));
        }
        (true, true) if ramp_splits(&j) => return Some((Type::Fork, beside(&j))),
        _ => {}
    }
    if is_fork(&j) {
        return Some((Type::Fork, beside(&j)));
    }
    if obvious(&j.taken, j.others.iter()) {
        return None;
    }
    if !j.taken.is_ahead() && !j.others.iter().any(WayOn::is_ahead) {
        let side = if angle > 0 {
            Modifier::Right
        } else {
            Modifier::Left
        };
        return Some((Type::EndOfRoad, side));
    }
    Some((turn(streets.same_street(a, b)), by_angle_or_side(&j)))
}

/// What is told at every junction of the path, each on its own, the two
/// ends of the path left out.
pub(super) fn maneuvers(streets: &Streets, path: &StreetPath) -> Vec<Told> {
    let mut out: Vec<Told> = Vec::new();
    // the entry of the roundabout the path is on, and the exits passed
    let mut entry: Option<usize> = None;
    let mut exits = 0;
    for at in 1..path.steps.len() {
        let (a, b) = (path.edge(at - 1), path.edge(at));
        let told = |kind, modifier| Told {
            kind,
            modifier: Some(modifier),
            exit: None,
            at,
            onto: at,
            named: at,
        };
        match (streets.is_ring(a), streets.is_ring(b)) {
            (false, true) => {
                entry = Some(out.len());
                exits = 0;
                out.push(told(Type::Roundabout, by_angle(streets.angle(a, b))));
            }
            (true, true) => {
                if streets.alternatives(a, b).any(|e| !streets.is_ring(e)) {
                    exits += 1;
                }
            }
            (true, false) => {
                if let Some(i) = entry.take() {
                    out[i].exit = Some(exits + 1);
                    out[i].named = at;
                }
                out.push(told(Type::ExitRoundabout, by_angle(streets.angle(a, b))));
            }
            (false, false) => {
                if let Some((kind, modifier)) = at_junction(streets, a, b) {
                    out.push(told(kind, modifier));
                }
            }
        }
    }
    out
}
