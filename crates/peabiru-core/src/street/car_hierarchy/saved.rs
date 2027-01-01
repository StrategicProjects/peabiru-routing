//! The car hierarchy in a saved network: the last three sections of the
//! file, the nodes, the arcs up and the arcs down (three, so that reading a
//! large one does not hold all its bytes beside what is made of them).
//!
//! Its tables are the arrays of [`CarHierarchy`] as they are in memory,
//! numbers of 32 bits one after the other, each table at a multiple of 8
//! bytes from the start of the file, with nothing to be worked out from
//! them.

use super::contract::{parallel, Side};
use super::states::step_weight;
use super::weight::Reading;
use super::{CarHierarchy, NONE};
use crate::flat::Flat;
use crate::saved::io::{all_below, Read, Sink, Source};
use crate::street::flags::ALLOWS_CAR;
use crate::street::StreetNetwork;

/// Shortcuts checked at a time.
const AT_ONCE: usize = 64;

impl Side {
    pub(crate) fn save(&self, to: &mut Sink) {
        to.vec(&self.off);
        to.vec(&self.arcs);
        to.vec(&self.mid);
    }

    /// The arcs of `n` nodes, with marks when they are `marked`. Each goes
    /// to a node after its own, and round by one before it.
    fn load(from: &mut Source, n: usize, marked: bool) -> Read<Side> {
        let what = "car hierarchy arcs";
        let off: Flat<u32> = from.flat_of(n + 1, what)?;
        let arcs: Flat<[u32; 2]> = from.flat()?;
        let mid: Flat<u32> = from.flat_of(arcs.len(), what)?;
        let side = Side { off, arcs, mid };
        if from.checks() {
            side.check(n, Reading::of(marked))?;
            if marked {
                side.check_parallel()?;
            }
        }
        Ok(side)
    }

    /// What [`Side::load`] says of the values.
    fn check(&self, n: usize, weights: Reading) -> Read<()> {
        let what = "car hierarchy arcs";
        let Side { off, arcs, .. } = self;
        if off[0] != 0 || off.windows(2).any(|w| w[0] > w[1]) || off[n] as usize != arcs.len() {
            return Err(format!("{what}: offsets out of order"));
        }
        let side = self;
        for (x, w) in (0..n as u32).zip(side.off.windows(2)) {
            let range = w[0] as usize..w[1] as usize;
            for (&[y, w], &mid) in side.arcs[range.clone()].iter().zip(&side.mid[range]) {
                let secs = weights.secs(w);
                if y <= x || y as usize >= n || (mid != NONE && mid >= x) || secs == 0 {
                    return Err(format!("{what}: an arc that no contraction leaves"));
                }
            }
        }
        Ok(())
    }
}

impl Side {
    /// With marks, whether the arcs of each node are in the order of the
    /// nodes they go to and then of their weights, and no two to the same
    /// node are one as good as the other. Those to a node then have other
    /// marks each, so that there are at most eight and this looks at each
    /// arc at most that many times.
    fn check_parallel(&self) -> Read<()> {
        let wrong = |why| Err(format!("car hierarchy arcs: {why}"));
        for w in self.off.windows(2) {
            let arcs = &self.arcs[w[0] as usize..w[1] as usize];
            for (i, b) in arcs.iter().enumerate() {
                for (k, a) in arcs[..i].iter().rev().enumerate() {
                    if k == 0 && a >= b {
                        return wrong("those of a node out of order");
                    }
                    if a[0] != b[0] {
                        break;
                    }
                    if Reading::as_good(a[1], b[1]) || Reading::as_good(b[1], a[1]) {
                        return wrong("two between the same nodes, one as good as the other");
                    }
                }
            }
        }
        Ok(())
    }
}

impl CarHierarchy {
    /// The arcs from each node to higher ones, and those from them.
    pub(crate) fn sides(&self) -> [&Side; 2] {
        [&self.up, &self.down]
    }

    pub(crate) fn save_nodes(&self, to: &mut Sink) {
        to.vec(&self.plain);
        to.vec(&self.edge);
        to.vec(&self.extra_edge);
        to.vec(&self.extra_node);
        to.vec(&self.extra_end);
        to.vec(&self.extra_progress);
    }

    /// Read the first of the three sections of the hierarchy of the car
    /// trips of `net`, to be given its arcs by [`CarHierarchy::load_up`]
    /// and [`CarHierarchy::load_down`]. A file may come from anywhere, so
    /// one of the three is an error unless
    ///
    /// - every edge, node, restriction and arc it names exists;
    /// - every edge a car may use has its plain node, no other edge has
    ///   one, and every node is that of an edge, once;
    /// - every arc goes up, or comes from above, and takes a second or
    ///   more;
    /// - on a network with road features, the arcs of a node are in order,
    ///   and of two to the same one none is as good as the other;
    /// - every shortcut goes round by a node before both its ends, where it
    ///   stands for two arcs that are there and take its seconds together,
    ///   and, on a network with road features, have its marks between them.
    ///
    /// (Of a file used in place, only the lengths are looked at:
    /// [`Source::checks`].)
    ///
    /// So every query ends and every way it finds can be unpacked, in its
    /// seconds. That the arcs of the graph are those of the streets, with
    /// their restrictions, is not checked here: a trip that a car may not
    /// make, or not in its seconds, is found out when it is driven
    /// ([`Router::drive`](crate::street::p2p::Router::drive)), and searched
    /// for instead. Nor is it that no arc is missing.
    pub(crate) fn load_nodes(from: &mut Source, net: &StreetNetwork) -> Read<CarHierarchy> {
        let n_edges = net.n_edges();
        let what = "car hierarchy nodes";
        let plain: Flat<u32> = from.flat_of(n_edges, what)?;
        let edge: Flat<u32> = from.flat()?;
        let what = "car hierarchy restrictions";
        let extra_edge: Flat<u32> = from.flat()?;
        let extra_node: Flat<u32> = from.flat_of(extra_edge.len(), what)?;
        let extra_end: Flat<u32> = from.flat_of(extra_edge.len(), what)?;
        let extra_progress: Flat<[u32; 2]> = from.flat()?;
        from.end()?;
        let h = CarHierarchy {
            plain,
            edge,
            extra_edge,
            extra_node,
            extra_end,
            extra_progress,
            marked: net.features.is_some(),
            ..CarHierarchy::default()
        };
        if from.checks() {
            h.check_nodes(net)?;
        }
        Ok(h)
    }

    /// The first two points of [`CarHierarchy::load_nodes`].
    fn check_nodes(&self, net: &StreetNetwork) -> Read<()> {
        let CarHierarchy {
            plain,
            edge,
            extra_edge,
            extra_node,
            extra_end,
            extra_progress,
            ..
        } = self;
        let n_edges = net.n_edges();
        let n = edge.len();
        let what = "car hierarchy nodes";
        all_below(edge, n_edges, what)?;
        if plain
            .iter()
            .enumerate()
            .any(|(e, &x)| x != NONE && edge.get(x as usize) != Some(&(e as u32)))
        {
            return Err(format!("{what}: an edge that is not that of its node"));
        }
        let open = |e: usize| net.edge_flags[e] & ALLOWS_CAR != 0;
        if plain
            .iter()
            .enumerate()
            .any(|(e, &x)| open(e) != (x != NONE))
        {
            return Err(format!(
                "{what}: an edge with a node that no car may use, or without one that a car may"
            ));
        }
        let what = "car hierarchy restrictions";
        all_below(extra_edge, n_edges, what)?;
        all_below(extra_node, n, what)?;
        if extra_edge.windows(2).any(|w| w[0] > w[1])
            || extra_end.windows(2).any(|w| w[0] > w[1])
            || extra_end.last().map_or(0, |&end| end as usize) != extra_progress.len()
        {
            return Err(format!("{what}: out of order"));
        }
        if extra_progress.iter().any(|&[r, pos]| {
            let rules = &net.restrictions;
            r as usize >= rules.len()
                || pos == 0
                || pos as usize > rules.at(r as usize).via_edges.len() + 1
        }) {
            return Err(format!("{what}: a place that is not in one"));
        }
        // every node once: the plain ones are of different edges, so those
        // that are left must be the extra ones
        let mut others = extra_node.to_vec();
        others.sort_unstable();
        others.dedup();
        let n_plain = plain.iter().filter(|&&x| x != NONE).count();
        let own = |(&x, &e): (&u32, &u32)| edge[x as usize] == e && plain[e as usize] != x;
        if n_plain + others.len() != n
            || others.len() != extra_node.len()
            || !extra_node.iter().zip(extra_edge).all(own)
        {
            return Err(format!("{what}: a node that is not that of one edge"));
        }
        Ok(())
    }

    pub(crate) fn load_up(&mut self, from: &mut Source) -> Read<()> {
        self.up = Side::load(from, self.edge.len(), self.marked)?;
        from.end()
    }

    /// The last of the three.
    pub(crate) fn load_down(&mut self, from: &mut Source) -> Read<()> {
        self.down = Side::load(from, self.edge.len(), self.marked)?;
        from.end()?;
        if from.checks() {
            self.check_shortcuts()?;
        }
        Ok(())
    }

    /// The last point of [`CarHierarchy::load_nodes`], for a hierarchy that keeps
    /// the others.
    ///
    /// The shortcuts are looked at some at a time, first where the arcs of
    /// their middle nodes are and then what these are: the processor waits
    /// for the memory of all of them at once and not of one after the
    /// other, which takes longer on the network of a country.
    fn check_shortcuts(&self) -> Read<()> {
        let mut some: Vec<[u32; 4]> = Vec::with_capacity(AT_ONCE);
        for (side, up) in [(&self.up, true), (&self.down, false)] {
            for (x, w) in (0..).zip(side.off.windows(2)) {
                let range = w[0] as usize..w[1] as usize;
                for (&[y, secs], &mid) in side.arcs[range.clone()].iter().zip(&side.mid[range]) {
                    if mid != NONE {
                        let (u, v) = if up { (x, y) } else { (y, x) };
                        some.push([u, v, mid, secs]);
                        if some.len() == AT_ONCE {
                            self.check_some(&some)?;
                            some.clear();
                        }
                    }
                }
            }
        }
        self.check_some(&some)
    }

    /// At most [`AT_ONCE`] shortcuts: from, to, middle node, weight.
    fn check_some(&self, shortcuts: &[[u32; 4]]) -> Read<()> {
        type Arcs<'a> = &'a [[u32; 2]];
        let mut lists: [(Arcs, Arcs); AT_ONCE] = [(&[], &[]); AT_ONCE];
        for (l, s) in lists.iter_mut().zip(shortcuts) {
            *l = (self.down.of(s[2]), self.up.of(s[2]));
        }
        let lists = &lists[..shortcuts.len()];
        let first = |l: Arcs| l.first().map_or(0, |a| a[0]);
        std::hint::black_box(lists.iter().fold(0, |x, l| x ^ first(l.0) ^ first(l.1)));
        let wrong = || {
            Err(
                "car hierarchy arcs: a shortcut that is not two arcs of its middle node"
                    .to_string(),
            )
        };
        if self.marked {
            // the middle node may have several arcs to the same one, up to
            // eight ([`Side::check_parallel`])
            let weights = Reading::of(true);
            for (l, &[u, v, _, weight]) in lists.iter().zip(shortcuts) {
                let (down, up) = (&l.0[parallel(l.0, u)], &l.1[parallel(l.1, v)]);
                let halves = |a: &[u32; 2]| up.iter().any(|b| weights.sum(a[1], b[1]) == weight);
                if !down.iter().any(halves) {
                    return wrong();
                }
            }
            return Ok(());
        }
        for (l, &[u, v, _, secs]) in lists.iter().zip(shortcuts) {
            // every arc is looked at: a loop that stops at the right one
            // costs more, as the processor cannot foresee where that is
            let half = |list: Arcs, y: u32| {
                list.iter().fold((0u32, 0u32), |(n, secs), a| {
                    let here = u32::from(a[0] == y);
                    (n + here, secs.wrapping_add(here * a[1]))
                })
            };
            let ((n, a), (m, b)) = (half(l.0, u), half(l.1, v));
            if (n, m) != (1, 1) || a.checked_add(b) != Some(secs) {
                return wrong();
            }
        }
        Ok(())
    }

    /// Whether every arc of the graph joins two edges that meet, in the
    /// seconds that the step takes on `net` and with the marks that it has. Not looked at when a file is
    /// read, as it takes some seconds on the network of a large country: a
    /// trip with another arc cannot be driven
    /// ([`Router::drive`](crate::street::p2p::Router::drive)), and is then
    /// searched for.
    pub(crate) fn check_steps(&self, net: &StreetNetwork) -> Read<()> {
        for (side, up) in [(&self.up, true), (&self.down, false)] {
            for x in 0..self.edge.len() as u32 {
                for (&[y, weight], &mid) in side.of(x).iter().zip(&side.mid[side.range(x)]) {
                    let (u, v) = if up { (x, y) } else { (y, x) };
                    let (e, f) = (self.edge[u as usize], self.edge[v as usize]);
                    if mid == NONE
                        && (net.edge_to(e as usize) != net.edge_from(f as usize)
                            || step_weight(net, e, f) != weight)
                    {
                        return Err(
                            "car hierarchy arcs: a step that the streets do not have".to_string()
                        );
                    }
                }
            }
        }
        Ok(())
    }
}
