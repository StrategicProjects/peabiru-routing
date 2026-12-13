//! Landmark lower bounds for car searches toward a destination (the "ALT"
//! bounds of A* search): the car times from a few vertices (landmarks) to
//! every vertex and from every vertex to them, on a graph of the network's
//! car edges that costs each edge its whole seconds and nothing else (no
//! turn costs, no turn restrictions, no rule against two links in a row).
//! A car path in the point-to-point search costs at least as much (each
//! step there is the same whole seconds plus a turn cost of 0 or more, and
//! the rules only forbid steps), so by the triangle inequality the times
//! give a lower bound of the time from any vertex to any other:
//! `d(v, x) >= d(L, x) - d(L, v)` and `d(v, x) >= d(v, L) - d(x, L)`.
//!
//! Built once per network, on the first car search toward a destination
//! (see [`super::p2p::CarBound`]): two searches per landmark over the car
//! edges, deterministic (landmarks chosen far apart, ties to the lowest
//! vertex). Two bytes per vertex and landmark in each direction.

use super::flags::ALLOWS_CAR;
use super::labels::cms_to_ms;
use super::StreetNetwork;
use std::cmp::Reverse;
use std::collections::BinaryHeap;

/// Number of landmarks.
const K: usize = 8;

/// Stored for a vertex the landmark does not reach (or that does not reach
/// it).
const UNREACHED: u16 = u16::MAX;
/// Stored for a time of `SATURATED` seconds or more, which is not known
/// exactly: a term that would need it exactly is left out.
const SATURATED: u16 = u16::MAX - 1;

#[derive(Debug, Clone, Default)]
pub(crate) struct Landmarks {
    /// Landmarks kept (0 when the network has no car edge).
    k: usize,
    /// Per vertex `v`, `2 * k` entries at `v * 2 * k`: the time from each
    /// landmark to `v`, then from `v` to each landmark (seconds, see
    /// `UNREACHED` and `SATURATED`).
    dist: Vec<u16>,
}

/// The whole seconds of directed edge `e` by car, as the point-to-point
/// search counts them before turn costs (`ceil(length / speed)`); 0 for an
/// edge with no speed.
fn car_seconds(net: &StreetNetwork, e: usize) -> u32 {
    let speed = cms_to_ms(net.edge_speed_cms[e]);
    if speed <= 0.0 {
        return 0;
    }
    let s = (f64::from(net.pair_length_mm[e / 2]) / 1000.0 / f64::from(speed)).ceil();
    if s.is_finite() && s >= 0.0 {
        s.min(f64::from(u32::MAX / 4)) as u32
    } else {
        0
    }
}

/// Car times from `source` to every vertex (`forward`) or from every
/// vertex to `source`, `u32::MAX` where unreached.
fn search(net: &StreetNetwork, secs: &[u32], source: usize, forward: bool) -> Vec<u32> {
    let n = net.n_vertices();
    let mut dist = vec![u32::MAX; n];
    let mut heap = BinaryHeap::new();
    dist[source] = 0;
    heap.push(Reverse((0u32, source as u32)));
    while let Some(Reverse((d, v))) = heap.pop() {
        let v = v as usize;
        if d > dist[v] {
            continue;
        }
        let edges = if forward {
            net.out_edges(v)
        } else {
            net.in_edges(v)
        };
        for &e in edges {
            let e = e as usize;
            if net.edge_flags[e] & ALLOWS_CAR == 0 {
                continue;
            }
            let w = if forward {
                net.edge_to(e)
            } else {
                net.edge_from(e)
            };
            let nd = d.saturating_add(secs[e]);
            if nd < dist[w] {
                dist[w] = nd;
                heap.push(Reverse((nd, w as u32)));
            }
        }
    }
    dist
}

fn stored(d: u32) -> u16 {
    if d == u32::MAX {
        UNREACHED
    } else {
        d.min(u32::from(SATURATED)) as u16
    }
}

impl Landmarks {
    pub(crate) fn of(net: &StreetNetwork) -> Landmarks {
        let n = net.n_vertices();
        let secs: Vec<u32> = (0..net.n_edges()).map(|e| car_seconds(net, e)).collect();
        // vertices a car can leave or enter
        let on_car = |v: usize| {
            net.out_edges(v)
                .iter()
                .chain(net.in_edges(v))
                .any(|&e| net.edge_flags[e as usize] & ALLOWS_CAR != 0)
        };
        let car_vertices: Vec<usize> = (0..n).filter(|&v| on_car(v)).collect();
        if car_vertices.is_empty() {
            return Landmarks::default();
        }
        // a start near the middle of the car vertices' box, then landmarks
        // each as far by car as possible from those already chosen
        let (mut lat0, mut lat1, mut lon0, mut lon1) = (i64::MAX, i64::MIN, i64::MAX, i64::MIN);
        for &v in &car_vertices {
            let (la, lo) = (i64::from(net.v_lat[v]), i64::from(net.v_lon[v]));
            lat0 = lat0.min(la);
            lat1 = lat1.max(la);
            lon0 = lon0.min(lo);
            lon1 = lon1.max(lo);
        }
        let (clat, clon) = ((lat0 + lat1) / 2, (lon0 + lon1) / 2);
        let start = *car_vertices
            .iter()
            .min_by_key(|&&v| {
                let dy = i64::from(net.v_lat[v]) - clat;
                let dx = i64::from(net.v_lon[v]) - clon;
                (dy * dy + dx * dx, v)
            })
            .expect("not empty");
        // the farthest from the chosen ones: `nearest[v]` is the least time
        // from a chosen landmark (or the start) to `v`, in both directions
        let mut nearest = vec![u32::MAX; n];
        let fold = |d_out: &[u32], d_in: &[u32], nearest: &mut [u32]| {
            for v in 0..n {
                let d = d_out[v].min(d_in[v]);
                if d < nearest[v] {
                    nearest[v] = d;
                }
            }
        };
        let s_out = search(net, &secs, start, true);
        let s_in = search(net, &secs, start, false);
        fold(&s_out, &s_in, &mut nearest);
        let mut chosen: Vec<(Vec<u32>, Vec<u32>)> = Vec::new();
        for _ in 0..K {
            let mut best: Option<(u32, usize)> = None;
            for &v in &car_vertices {
                let d = nearest[v];
                if d == u32::MAX || d == 0 {
                    continue;
                }
                if best.map_or(true, |(bd, _)| d > bd) {
                    best = Some((d, v));
                }
            }
            let Some((_, l)) = best else { break };
            let d_out = search(net, &secs, l, true);
            let d_in = search(net, &secs, l, false);
            fold(&d_out, &d_in, &mut nearest);
            nearest[l] = 0;
            chosen.push((d_out, d_in));
        }
        let k = chosen.len();
        let mut dist = vec![UNREACHED; n * 2 * k];
        for v in 0..n {
            let row = &mut dist[v * 2 * k..(v + 1) * 2 * k];
            for (i, (d_out, d_in)) in chosen.iter().enumerate() {
                row[i] = stored(d_out[v]);
                row[k + i] = stored(d_in[v]);
            }
        }
        Landmarks { k, dist }
    }

    /// The landmark times of vertex `v` (empty without landmarks).
    #[inline]
    pub(crate) fn row(&self, v: usize) -> &[u16] {
        &self.dist[v * 2 * self.k..(v + 1) * 2 * self.k]
    }

    /// A lower bound of the car seconds from vertex `v` to the vertex of
    /// `target` (its row): the largest of the landmarks' bounds that are
    /// known, 0 when none is.
    #[inline]
    pub(crate) fn lower_bound(&self, v: usize, target: &[u16]) -> i32 {
        let k = self.k;
        let row = self.row(v);
        let mut best = 0i32;
        for i in 0..k {
            // from the landmark: d(L, x) - d(L, v)
            let (lx, lv) = (target[i], row[i]);
            if lv < SATURATED && lx != UNREACHED {
                best = best.max(i32::from(lx) - i32::from(lv));
            }
            // to the landmark: d(v, L) - d(x, L)
            let (vl, xl) = (row[k + i], target[k + i]);
            if xl < SATURATED && vl != UNREACHED {
                best = best.max(i32::from(vl) - i32::from(xl));
            }
        }
        best
    }
}
