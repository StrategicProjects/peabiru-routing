//! The way of a new line along the streets: the shortest path, by
//! distance, between the places of two stops on the streets cars may use.
//!
//! Each stop is put on the nearest street a car may use (as a point is
//! linked to the streets for a trip by car: within 300 m, or else within
//! 1.6 km), and the path runs from one of those places to the other on
//! the edges that allow cars, each in the direction it allows (one-way
//! streets are respected). Turn restrictions are not read, and the
//! connectors of stops and of park-and-rides are not streets. Of paths of
//! equal length the one found first is kept, which depends on the network
//! alone.

use crate::street::flags::{ALLOWS_CAR, LINK};
use crate::street::geom::FIXED_FACTOR;
use crate::street::link::{find_split, Split};
use crate::street::{Mode, StreetNetwork};
use std::cmp::Reverse;
use std::collections::BinaryHeap;

/// A path along the streets: its length and its points, `[lon, lat]`
/// degrees, from the place of the first stop on the streets to that of
/// the second (at least one point).
pub(super) struct StreetPath {
    pub mm: i64,
    pub points: Vec<[f64; 2]>,
}

/// The searches of one scenario: buffers the size of the network, reset
/// after each search.
pub(super) struct PathFinder {
    dist: Vec<i64>,
    /// The edge each vertex was reached by; `u32::MAX` at a start.
    parent: Vec<u32>,
    touched: Vec<u32>,
    scratch: Vec<u32>,
}

fn degrees((lat, lon): (i32, i32)) -> [f64; 2] {
    [f64::from(lon) / FIXED_FACTOR, f64::from(lat) / FIXED_FACTOR]
}

fn allows(net: &StreetNetwork, e: usize) -> bool {
    let f = net.edge_flags[e];
    f & ALLOWS_CAR != 0 && f & LINK == 0
}

impl PathFinder {
    pub(super) fn new() -> Self {
        PathFinder {
            dist: Vec::new(),
            parent: Vec::new(),
            touched: Vec::new(),
            scratch: Vec::new(),
        }
    }

    /// Where a stop at `(lat, lon)` is on the streets cars may use, or
    /// `None` when there is none within 1.6 km.
    pub(super) fn place(&mut self, net: &StreetNetwork, lat: f64, lon: f64) -> Option<Split> {
        find_split(net, lat, lon, Mode::Car, &mut self.scratch)
    }

    /// The shortest path from `a` to `b`, or `None` when no car can go
    /// from the one to the other.
    pub(super) fn path(&mut self, net: &StreetNetwork, a: &Split, b: &Split) -> Option<StreetPath> {
        let n = net.n_vertices();
        if self.dist.len() != n {
            self.dist = vec![i64::MAX; n];
            self.parent = vec![u32::MAX; n];
            self.touched.clear();
        }
        let (ka, kb) = (a.edge as usize / 2, b.edge as usize / 2);
        let (forward_a, backward_a) = (allows(net, 2 * ka), allows(net, 2 * ka + 1));
        let (forward_b, backward_b) = (allows(net, 2 * kb), allows(net, 2 * kb + 1));
        // along the one street, when both are on it
        let mut best: Option<(i64, End)> = None;
        if ka == kb {
            let along = i64::from(b.distance0_mm) - i64::from(a.distance0_mm);
            if (along >= 0 && forward_a) || (along <= 0 && backward_a) {
                best = Some((along.abs(), End::Along));
            }
        }
        let mut heap: BinaryHeap<Reverse<(i64, u32)>> = BinaryHeap::new();
        let mut start = |v: u32, d: i32, this: &mut Self| {
            let d = i64::from(d);
            if d < this.dist[v as usize] {
                if this.dist[v as usize] == i64::MAX {
                    this.touched.push(v);
                }
                this.dist[v as usize] = d;
                this.parent[v as usize] = u32::MAX;
                heap.push(Reverse((d, v)));
            }
        };
        if forward_a {
            start(a.vertex1, a.distance1_mm, self);
        }
        if backward_a {
            start(a.vertex0, a.distance0_mm, self);
        }
        while let Some(Reverse((d, v))) = heap.pop() {
            if d > self.dist[v as usize] {
                continue;
            }
            if best.as_ref().is_some_and(|(total, _)| d >= *total) {
                break;
            }
            // the end of the path, from either end of its street
            if forward_b && v == b.vertex0 {
                let total = d + i64::from(b.distance0_mm);
                if best.as_ref().map_or(true, |(t, _)| total < *t) {
                    best = Some((total, End::From0));
                }
            }
            if backward_b && v == b.vertex1 {
                let total = d + i64::from(b.distance1_mm);
                if best.as_ref().map_or(true, |(t, _)| total < *t) {
                    best = Some((total, End::From1));
                }
            }
            for &e in net.out_edges(v as usize) {
                if !allows(net, e as usize) {
                    continue;
                }
                let to = net.edge_to(e as usize);
                let d1 = d + i64::from(net.pair_length_mm[e as usize / 2].max(0));
                if d1 < self.dist[to] {
                    if self.dist[to] == i64::MAX {
                        self.touched.push(to as u32);
                    }
                    self.dist[to] = d1;
                    self.parent[to] = e;
                    heap.push(Reverse((d1, to as u32)));
                }
            }
        }
        let out = best.map(|(mm, end)| StreetPath {
            mm,
            points: self.points(net, a, b, end),
        });
        for &v in &self.touched {
            self.dist[v as usize] = i64::MAX;
            self.parent[v as usize] = u32::MAX;
        }
        self.touched.clear();
        out
    }

    /// The points of the path that ends as `end` says.
    fn points(&self, net: &StreetNetwork, a: &Split, b: &Split, end: End) -> Vec<[f64; 2]> {
        let (ka, kb) = (a.edge as usize / 2, b.edge as usize / 2);
        let of = |k: usize| -> Vec<[f64; 2]> { net.pair_points(k).map(degrees).collect() };
        let (pa, pb) = (
            degrees((a.fixed_lat, a.fixed_lon)),
            degrees((b.fixed_lat, b.fixed_lon)),
        );
        // the points of a street after the segment `seg` (towards its to
        // vertex) and up to it (towards its from vertex, in that order)
        let after = |pts: &[[f64; 2]], seg: u32| pts[(seg as usize + 1).min(pts.len())..].to_vec();
        let before = |pts: &[[f64; 2]], seg: u32| {
            let mut p = pts[..(seg as usize + 1).min(pts.len())].to_vec();
            p.reverse();
            p
        };
        let mut out = vec![pa];
        match end {
            End::Along => {
                let pts = of(ka);
                let (sa, sb) = (a.seg as usize, b.seg as usize);
                if b.distance0_mm >= a.distance0_mm {
                    if sa < sb {
                        out.extend_from_slice(&pts[sa + 1..(sb + 1).min(pts.len())]);
                    }
                } else if sb < sa {
                    let mut mid = pts[sb + 1..(sa + 1).min(pts.len())].to_vec();
                    mid.reverse();
                    out.extend(mid);
                }
            }
            End::From0 | End::From1 => {
                let last = if matches!(end, End::From0) {
                    b.vertex0
                } else {
                    b.vertex1
                };
                // the edges, from the last back to the start
                let mut edges = Vec::new();
                let mut v = last;
                while self.parent[v as usize] != u32::MAX {
                    let e = self.parent[v as usize] as usize;
                    edges.push(e);
                    v = net.edge_from(e) as u32;
                }
                let pts = of(ka);
                if v == a.vertex1 && allows(net, 2 * ka) && self.starts_at(a, v, true) {
                    out.extend(after(&pts, a.seg));
                } else {
                    out.extend(before(&pts, a.seg));
                }
                for &e in edges.iter().rev() {
                    let mut pts = of(e / 2);
                    if e % 2 == 1 {
                        pts.reverse();
                    }
                    out.extend(pts);
                }
                let pts = of(kb);
                if matches!(end, End::From0) {
                    let mut p = before(&pts, b.seg);
                    p.reverse();
                    out.extend(p);
                } else {
                    let mut p = after(&pts, b.seg);
                    p.reverse();
                    out.extend(p);
                }
            }
        }
        out.push(pb);
        out.dedup();
        out
    }

    /// Whether the search left the street of `a` by its to vertex `v`
    /// (`forward`) rather than reaching `v` from its from vertex when the
    /// two are the same vertex (a loop).
    fn starts_at(&self, a: &Split, v: u32, forward: bool) -> bool {
        if a.vertex0 != a.vertex1 {
            return true;
        }
        // a loop: the start that gave `v` its distance
        let d = self.dist[v as usize];
        if forward {
            d == i64::from(a.distance1_mm)
        } else {
            d == i64::from(a.distance0_mm)
        }
    }
}

/// How a path reaches its end: along the street it started on, or from
/// the from or the to vertex of the street of the end.
#[derive(Clone, Copy)]
enum End {
    Along,
    From0,
    From1,
}
