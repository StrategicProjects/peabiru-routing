//! What a car needs of a street network and nothing else
//! ([`BuildOptions::car_only`](crate::BuildOptions::car_only)).
//!
//! Kept are the edge pairs that a car may use in one direction at least,
//! as the build of the whole network leaves them: cut where any other
//! street, path or stop of theirs meets them, although the other is gone.
//! Each edge takes whole seconds, so a street in fewer and longer edges
//! would not take the same time. A pair no car may use is kept when a turn
//! restriction of the ones kept passes over it: one that only lets a car go
//! where it may not (`only_straight_on` into a footway) leaves it nowhere to
//! go, as in the whole network.
//!
//! So a car goes from one kept edge to another in the same seconds as in the
//! whole network. A point can only differ in the edge it is linked to, and
//! does not: a point links to the nearest edge its mode may use, which is
//! kept.

use super::flags::{ALLOWS_CAR, RESTRICTION_START};
use super::link::EdgeIndex;
use super::restrictions::{Restrictions, Rule};
use super::StreetNetwork;
use crate::flat::{Flat, Plain};

/// In place of the new number of what is not kept.
const GONE: u32 = u32::MAX;

/// The new number of each of `kept.len()` things, and how many are kept.
fn numbered(kept: &[bool]) -> (Vec<u32>, usize) {
    let mut n = 0u32;
    let number = |&k: &bool| match k {
        true => {
            n += 1;
            n - 1
        }
        false => GONE,
    };
    let numbers = kept.iter().map(number).collect();
    (numbers, n as usize)
}

/// The values of the things that are kept, in the same order; the others
/// are let go of at once, so that there never are two networks.
fn only<T: Plain>(mut values: Flat<T>, kept: impl Fn(usize) -> bool) -> Flat<T> {
    let all = values.own();
    let mut i = 0;
    all.retain(|_| {
        i += 1;
        kept(i - 1)
    });
    all.shrink_to_fit();
    values
}

/// `net`, just built and without a car hierarchy, with only what a car
/// needs.
pub(crate) fn keep_what_a_car_needs(mut net: StreetNetwork, n_threads: usize) -> StreetNetwork {
    let by_car = |e: u32| net.edge_flags[e as usize] & ALLOWS_CAR != 0;
    let mut pair_kept: Vec<bool> = net
        .edge_flags
        .chunks_exact(2)
        .map(|f| (f[0] | f[1]) & ALLOWS_CAR != 0)
        .collect();
    for r in net.restrictions.iter().filter(|r| by_car(r.from_edge)) {
        for &e in r.via_edges.iter().chain([&r.to_edge]) {
            pair_kept[e as usize / 2] = true;
        }
    }
    let (new_pair, n_pairs) = numbered(&pair_kept);
    let mut vertex_kept = vec![false; net.n_vertices()];
    for (k, _) in pair_kept.iter().enumerate().filter(|k| *k.1) {
        vertex_kept[net.pair_from[k] as usize] = true;
        vertex_kept[net.pair_to[k] as usize] = true;
    }
    let (new_vertex, _) = numbered(&vertex_kept);

    let pair = |k: usize| pair_kept[k];
    let edge = |e: usize| pair_kept[e / 2];
    let vertex = |v: usize| vertex_kept[v];
    let ends = |ends: Flat<u32>| {
        let mut ends = only(ends, pair);
        ends.iter_mut().for_each(|v| *v = new_vertex[*v as usize]);
        ends
    };

    // the restrictions a car can be in, by the new numbers of their edges
    let new_edge = |e: u32| match new_pair[e as usize / 2] {
        GONE => GONE,
        k => 2 * k + e % 2,
    };
    let renumbered = |list: &Restrictions| {
        let mut out = Restrictions::default();
        for r in list.iter().filter(|r| by_car(r.from_edge)) {
            let via_edges: Vec<u32> = r.via_edges.iter().map(|&e| new_edge(e)).collect();
            let rule = Rule {
                from_edge: new_edge(r.from_edge),
                via_edges: &via_edges,
                to_edge: new_edge(r.to_edge),
                ..r
            };
            // Of `restrictions`, all have their edges. Of those of reverse
            // searches, which all forbid one, some are onto edges for
            // bicycles alone: no car is there to be stopped.
            if rule.to_edge != GONE && !via_edges.contains(&GONE) {
                out.push(rule);
            }
        }
        out
    };
    let restrictions = renumbered(&net.restrictions);
    let reverse_restrictions = renumbered(&net.reverse_restrictions);

    // the lists of edges and the index are made again
    net.out_offsets = Flat::default();
    net.out_edges = Flat::default();
    net.in_offsets = Flat::default();
    net.in_edges = Flat::default();
    net.index = EdgeIndex::default();
    let mut pair_geom = Vec::with_capacity(n_pairs);
    let n_geom = (0..).zip(&net.pair_geom).filter(|(k, _)| pair(*k));
    let n_geom = n_geom.map(|(_, [a, b])| (b - a) as usize).sum();
    let mut geom = Vec::with_capacity(n_geom);
    for (_, &[a, b]) in (0..).zip(&net.pair_geom).filter(|(k, _)| pair(*k)) {
        let start = geom.len() as u32;
        geom.extend_from_slice(&net.geom[a as usize..b as usize]);
        pair_geom.push([start, geom.len() as u32]);
    }
    net.geom = Flat::default();
    let mut edge_flags = only(net.edge_flags, edge);
    for f in &mut edge_flags {
        *f &= !RESTRICTION_START;
    }
    for &e in &restrictions.from_edge {
        edge_flags[e as usize] |= RESTRICTION_START;
    }

    let mut out = StreetNetwork {
        v_lat: only(net.v_lat, vertex),
        v_lon: only(net.v_lon, vertex),
        v_flags: only(net.v_flags, vertex),
        pair_from: ends(net.pair_from),
        pair_to: ends(net.pair_to),
        pair_length_mm: only(net.pair_length_mm, pair),
        pair_way: only(net.pair_way, pair),
        pair_class: only(net.pair_class, pair),
        names: net.names.as_ref().map(|names| names.only(pair)),
        features: net.features.as_ref().map(|all| all.only(pair)),
        // the box of the data, as in the whole network: grids over it are
        // the same
        envelope: net.envelope,
        pair_geom: pair_geom.into(),
        geom: geom.into(),
        pair_in_brad: only(net.pair_in_brad, pair),
        pair_out_brad: only(net.pair_out_brad, pair),
        edge_flags,
        edge_speed_cms: only(net.edge_speed_cms, edge),
        restriction_starts: restrictions.starts().into(),
        reverse_restrictions,
        restrictions,
        car_only: true,
        ..StreetNetwork::default()
    };
    super::build::build_adjacency(&mut out);
    out.index = EdgeIndex::build(&out, n_threads);
    out
}

#[cfg(test)]
mod tests;
