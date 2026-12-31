//! The seconds of a car trip worked out from its edges alone, for the tests
//! and the comparison tool of the repository.

use super::Trip;
use crate::street::flags::{ALLOWS_CAR, LINK};
use crate::street::link::Split;
use crate::street::p2p::AtEnds;
use crate::street::StreetNetwork;

/// The seconds of a trip worked out from the edges alone, by code of its
/// own: `None` when it is not one a car may make.
///
/// `there`: the ends of its street that the destination is at, where the
/// trip ends without going onto it.
pub(crate) fn cost(
    net: &StreetNetwork,
    trip: &Trip,
    start: (u32, i32),
    to: &Split,
    there: AtEnds,
) -> Option<i32> {
    let there = there[trip.onto as usize % 2];
    let seconds = |mm: i32, e: usize| {
        f64::from(mm) / 1000.0 / f64::from((f64::from(net.edge_speed_cms[e]) / 100.0) as f32)
    };
    if trip.edges[0] != start.0 {
        return None;
    }
    let mut all = trip.edges.clone();
    all.push(trip.onto);
    let mut t = start.1;
    for (i, w) in all.windows(2).enumerate() {
        let (e, f) = (w[0] as usize, w[1] as usize);
        let last = i + 2 == all.len();
        if net.edge_to(e) != net.edge_from(f) {
            return None;
        }
        let turn = {
            let a = (net.out_angle(e) - net.in_angle(f)).rem_euclid(360);
            match a {
                27..=152 => 30,
                153..=206 => 90,
                207..=332 => 10,
                _ => 0,
            }
        };
        if last && there {
            break;
        } else if last {
            let mm = if trip.onto == to.edge {
                to.distance0_mm
            } else {
                to.distance1_mm
            };
            t += turn + (seconds(mm, f) + 0.5).floor() as i32;
        } else {
            if net.edge_flags[f] & ALLOWS_CAR == 0
                || net.edge_flags[e] & net.edge_flags[f] & LINK != 0
            {
                return None;
            }
            t += (turn + seconds(net.pair_length_mm[f / 2], f).ceil() as i32).max(1);
        }
    }
    for (i, &e) in trip.edges.iter().enumerate() {
        for r in net.restrictions_starting_at(e) {
            let r = net.restrictions.at(r as usize);
            let mut rule = r.via_edges.to_vec();
            rule.push(r.to_edge);
            // going onto the street of a destination that is there is no step
            let after = &all[i + 1..all.len() - usize::from(there)];
            let same = after.iter().zip(&rule).take_while(|(a, b)| a == b).count();
            // a car that enters the first edge of a restriction again
            // starts it again, whatever it was in the middle of
            let again = after[..same].contains(&r.from_edge);
            let broken = if r.only {
                same < rule.len() && same < after.len()
            } else {
                same == rule.len()
            };
            if broken && !again {
                return None;
            }
        }
    }
    Some(t)
}
