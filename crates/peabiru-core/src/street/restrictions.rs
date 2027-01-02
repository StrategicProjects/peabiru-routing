//! Turn restrictions from OSM `type=restriction` relations (R5
//! `StreetLayer.applyTurnRestriction`). Restrictions apply to cars only.

use super::StreetNetwork;
use crate::flat::Flat;
use crate::osm::pbf::{tag, Member, MemberKind, Relation, Role};
use crate::osm::ways::Ways;
use std::collections::HashMap;

/// A turn restriction over directed edges: from `from_edge`, through
/// `via_edges` in order, onto `to_edge`. A `no_` restriction forbids reaching
/// `to_edge` that way; an `only_` one forbids everything else.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TurnRestriction {
    /// OSM relation id.
    pub relation: i64,
    pub only: bool,
    pub from_edge: u32,
    pub via_edges: Vec<u32>,
    pub to_edge: u32,
}

/// The turn restrictions of a network, a column for each thing kept of
/// them and their via edges end to end.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Restrictions {
    pub(super) relation: Flat<i64>,
    /// 0 or 1.
    pub(super) only: Flat<u8>,
    pub(super) from_edge: Flat<u32>,
    pub(super) to_edge: Flat<u32>,
    /// The via edges of restriction `i` are
    /// `via[via_offsets[i]..via_offsets[i + 1]]`.
    pub(super) via_offsets: Flat<u32>,
    pub(super) via: Flat<u32>,
}

/// One of [`Restrictions`]: a [`TurnRestriction`] read where it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Rule<'a> {
    pub(crate) relation: i64,
    pub(crate) only: bool,
    pub(crate) from_edge: u32,
    pub(crate) via_edges: &'a [u32],
    pub(crate) to_edge: u32,
}

impl Default for Restrictions {
    fn default() -> Self {
        Restrictions {
            relation: Flat::default(),
            only: Flat::default(),
            from_edge: Flat::default(),
            to_edge: Flat::default(),
            via_offsets: vec![0].into(),
            via: Flat::default(),
        }
    }
}

impl Restrictions {
    pub(crate) fn len(&self) -> usize {
        self.relation.len()
    }

    #[cfg(test)]
    pub(crate) fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Which of its arrays are used where a saved network is.
    #[cfg(test)]
    pub(crate) fn in_place(&self) -> Vec<(&'static str, bool)> {
        vec![
            ("relation", self.relation.is_in_place()),
            ("only", self.only.is_in_place()),
            ("from_edge", self.from_edge.is_in_place()),
            ("to_edge", self.to_edge.is_in_place()),
            ("via_offsets", self.via_offsets.is_in_place()),
            ("via", self.via.is_in_place()),
        ]
    }

    /// Restriction `i`, which is one of them.
    #[inline]
    pub(crate) fn at(&self, i: usize) -> Rule<'_> {
        let (start, end) = (self.via_offsets[i], self.via_offsets[i + 1]);
        Rule {
            relation: self.relation[i],
            only: self.only[i] != 0,
            from_edge: self.from_edge[i],
            via_edges: &self.via[start as usize..end as usize],
            to_edge: self.to_edge[i],
        }
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = Rule<'_>> + Clone {
        (0..self.len()).map(|i| self.at(i))
    }

    pub(crate) fn push(&mut self, r: Rule) {
        self.relation.push(r.relation);
        self.only.push(u8::from(r.only));
        self.from_edge.push(r.from_edge);
        self.to_edge.push(r.to_edge);
        self.via.extend_from_slice(r.via_edges);
        self.via_offsets.push(self.via.len() as u32);
    }

    /// The list of [`StreetNetwork::restriction_starts`]: the edge each
    /// starts from and its number, sorted.
    pub(crate) fn starts(&self) -> Vec<[u32; 2]> {
        let mut starts: Vec<[u32; 2]> = (0..).zip(&self.from_edge).map(|(i, &e)| [e, i]).collect();
        starts.sort_unstable();
        starts
    }
}

impl Rule<'_> {
    /// Whether its via edges are of a way each, as R5 has them for every
    /// restriction. Where a via way is of several edges, which
    /// other streets, stops or park-and-rides cut it in, R5 has one of
    /// them, and a restriction that is not this one: there is no order of
    /// its edges to read this one in (`Router::via_fresh`).
    pub(crate) fn via_is_by_way(&self, net: &StreetNetwork) -> bool {
        let way = |e: u32| net.pair_way[e as usize / 2];
        self.via_edges.windows(2).all(|w| way(w[0]) != way(w[1]))
    }
}

#[cfg(test)]
impl Rule<'_> {
    /// All of its edges: the one it is from, the via edges and the one onto
    /// which it is.
    pub(crate) fn along(&self) -> Vec<u32> {
        let mut edges = vec![self.from_edge];
        edges.extend_from_slice(self.via_edges);
        edges.push(self.to_edge);
        edges
    }
}

impl TurnRestriction {
    pub(crate) fn rule(&self) -> Rule<'_> {
        Rule {
            relation: self.relation,
            only: self.only,
            from_edge: self.from_edge,
            via_edges: &self.via_edges,
            to_edge: self.to_edge,
        }
    }
}

/// Most partial paths the via-way search keeps. R5 enumerates every
/// ordering of the via ways that chains from the from-way, which grows
/// factorially when via ways share nodes; a relation that needs more paths
/// than this is dropped, as R5 drops one it cannot resolve. Real
/// restrictions (one to a few via ways in a chain) need a handful.
const MAX_VIA_PATHS: usize = 1_000;

/// The members of the relations of a file that the file has, by id.
pub(crate) struct MembersPresent<'a> {
    pub(crate) nodes: &'a [i64],
    pub(crate) ways: &'a [i64],
}

/// What the restrictions need to know of the ways of the file once these
/// have become edges.
pub(crate) struct RestrictionWays {
    /// The nodes of the ways of each restriction with a via way.
    nodes: HashMap<i64, Vec<i64>>,
    /// The nodes that are the via of a restriction.
    via: Vec<i64>,
}

impl RestrictionWays {
    pub(crate) fn of(relations: &[Relation], ways: &Ways) -> Self {
        let mut nodes = HashMap::new();
        let mut via = Vec::new();
        for r in relations {
            let is_via = |m: &&Member| m.role == Role::Via;
            via.extend(
                r.members
                    .iter()
                    .filter(is_via)
                    .filter(|m| m.kind == MemberKind::Node)
                    .map(|m| m.id),
            );
            let mut vias = r.members.iter().filter(is_via);
            if vias.any(|m| m.kind == MemberKind::Way) {
                for m in r.members.iter().filter(|m| m.kind == MemberKind::Way) {
                    if let Some(way) = ways.get(m.id) {
                        nodes.entry(m.id).or_insert_with(|| way.nodes().collect());
                    }
                }
            }
        }
        RestrictionWays { nodes, via }
    }

    /// The vertex, by `vertex_of`, of every node a restriction may be about
    /// that has one.
    pub(crate) fn vertices(
        &self,
        mut vertex_of: impl FnMut(i64) -> Option<u32>,
    ) -> HashMap<i64, u32> {
        let nodes = self.nodes.values().flatten().chain(&self.via);
        nodes.filter_map(|&id| Some((id, vertex_of(id)?))).collect()
    }
}

/// Build the network's restrictions from the relations of a file, in the
/// order of their ids. `vertex_of` maps an OSM node id to the
/// last vertex created for it (R5 `vertexIndexForOsmNode`).
pub(crate) fn apply_turn_restrictions(
    net: &mut StreetNetwork,
    relations: &[Relation],
    present: &MembersPresent,
    ways: &RestrictionWays,
    vertex_of: &dyn Fn(i64) -> Option<u32>,
) {
    for rel in relations {
        if let Some(r) = restriction_from_relation(net, present, &ways.nodes, vertex_of, rel) {
            net.restrictions.push(r.rule());
        }
    }
    net.reverse_restrictions = reversed(net);
    net.restriction_starts = net.restrictions.starts().into();
    for &[e, _] in &net.restriction_starts {
        net.edge_flags[e as usize] |= super::flags::RESTRICTION_START;
    }
}

/// The restrictions of reverse searches (R5
/// `StreetLayer.addReverseTurnRestriction`), made of the others.
fn reversed(net: &StreetNetwork) -> Restrictions {
    let mut out = Restrictions::default();
    for r in net.restrictions.iter() {
        if r.only {
            for r in remap(net, r) {
                out.push(r.rule());
            }
        } else {
            out.push(r);
        }
    }
    out
}

/// The streets that were cut in two since the restrictions were made, which
/// are about the edges there were then, until [`Cuts::mend`] makes them mean
/// the same turns on the edges there are. R5 leaves them as they are: a cut
/// then lets a car make a forbidden turn (the edge the restriction starts on
/// no longer ends at the junction), or closes a street on which an `only_`
/// restriction starts or goes on (no edge goes from there onto the next one).
#[derive(Debug, Default)]
#[must_use = "the restrictions are wrong until `mend`"]
pub(crate) struct Cuts {
    /// Of a pair that is a part of a street cut, the pair of the next part,
    /// in the forward direction. The first part has the number that the
    /// whole had.
    next: HashMap<u32, u32>,
}

impl Cuts {
    /// Pair `k` now ends where the new pair `n` starts, which ends where `k`
    /// did.
    pub(super) fn cut(&mut self, k: usize, n: usize) {
        let (k, n) = (k as u32, n as u32);
        if let Some(after) = self.next.insert(k, n) {
            self.next.insert(n, after);
        }
    }

    /// The edges that edge `e` of before the cuts is now, in the order of
    /// travel, which is the other one for a backward edge.
    fn parts(&self, e: u32) -> Vec<u32> {
        let mut parts = vec![e];
        let mut k = e / 2;
        while let Some(&n) = self.next.get(&k) {
            parts.push(2 * n + e % 2);
            k = n;
        }
        if e % 2 == 1 {
            parts.reverse();
        }
        parts
    }

    /// Make the restrictions of `net`, those of reverse searches and where
    /// they start be about the parts of the streets: a turn is from the last
    /// part of its edge onto the first part of the other, along every part
    /// of the edges in between. To be called once the lists of the edges of
    /// each vertex are those of after the cuts.
    pub(crate) fn mend(self, net: &mut StreetNetwork) {
        let is_cut = |&e: &u32| self.next.contains_key(&(e / 2));
        let concerns = |list: &Restrictions| {
            let edges = list.from_edge.iter().chain(&list.via);
            edges.chain(&list.to_edge).any(is_cut)
        };
        if !concerns(&net.restrictions) && !concerns(&net.reverse_restrictions) {
            return;
        }
        let mut mended = Restrictions::default();
        for r in net.restrictions.iter() {
            let via_edges: Vec<u32> = r.via_edges.iter().flat_map(|&e| self.parts(e)).collect();
            let (from, to) = (self.parts(r.from_edge), self.parts(r.to_edge));
            mended.push(Rule {
                from_edge: from[from.len() - 1],
                via_edges: &via_edges,
                to_edge: to[0],
                ..r
            });
        }
        net.restriction_starts = mended.starts().into();
        net.restrictions = mended;
        net.reverse_restrictions = reversed(net);
        // both parts of a cut edge were given its flags
        for k in self.next.iter().flat_map(|(&k, &n)| [k, n]) {
            for e in [2 * k, 2 * k + 1] {
                let starts = net.restrictions_starting_at(e).next().is_some();
                let flags = &mut net.edge_flags[e as usize];
                *flags &= !super::flags::RESTRICTION_START;
                if starts {
                    *flags |= super::flags::RESTRICTION_START;
                }
            }
        }
    }
}

/// `TurnRestriction.remap`: an `only_` restriction as the `no_` ones that
/// R5's reverse searches use instead. From the end of the from edge and of
/// each via edge, every edge out of it that cars or bicycles may use and
/// that is not the next one of the restriction gets a `no_` restriction
/// from the from edge, through the via edges so far, onto that edge. But for
/// the connectors of stops and park-and-rides, of which R5 has none yet when
/// it makes these: a search passes by no stop.
fn remap(net: &StreetNetwork, r: Rule) -> Vec<TurnRestriction> {
    use super::flags::{ALLOWS_BIKE, ALLOWS_CAR, LINK};
    let mut out = Vec::new();
    let n = r.via_edges.len();
    for pos in 0..=n {
        // pos 0 is R5's -1: the from edge
        let current = if pos == 0 {
            r.from_edge
        } else {
            r.via_edges[pos - 1]
        };
        let next = if pos < n { r.via_edges[pos] } else { r.to_edge };
        let v = net.edge_to(current as usize);
        for &e in net.out_edges(v) {
            let flags = net.edge_flags[e as usize];
            if e == next || flags & LINK != 0 {
                continue;
            }
            if flags & (ALLOWS_CAR | ALLOWS_BIKE) != 0 {
                out.push(TurnRestriction {
                    relation: r.relation,
                    only: false,
                    from_edge: r.from_edge,
                    via_edges: r.via_edges[..pos].to_vec(),
                    to_edge: e,
                });
            }
        }
    }
    out
}

/// The unique edge among `edges` whose OSM way is `way`; `Err` if there are
/// two (R5 treats that as ambiguous), `Ok(None)` if there is none.
fn unique_edge_of_way(net: &StreetNetwork, edges: &[u32], way: i64) -> Result<Option<u32>, ()> {
    let mut found = None;
    for &e in edges {
        if net.pair_way[e as usize / 2] == way {
            if found.is_some() {
                return Err(());
            }
            found = Some(e);
        }
    }
    Ok(found)
}

/// The edges along `way` from the vertex `entry` to the vertex `exit`: all of
/// them, as other streets may cut the way in several. `None` when it does not
/// go from one to the other, and, as for the ways a turn is from and onto,
/// when two of its edges enter `exit`. The pairs of a way follow one another
/// in its order, so this is for a network that nothing was cut of yet.
fn edges_along(net: &StreetNetwork, way: i64, entry: usize, exit: usize) -> Option<Vec<u32>> {
    let mut e = unique_edge_of_way(net, net.in_edges(exit), way).ok()??;
    let mut edges = vec![e];
    while net.edge_from(e as usize) != entry {
        // the edge that the way has before this one, in the same direction
        let before = match e % 2 {
            0 => e.checked_sub(2)?,
            _ => e + 2,
        };
        let there = net.pair_way.get(before as usize / 2) == Some(&way);
        if !there || net.edge_to(before as usize) != net.edge_from(e as usize) {
            return None;
        }
        e = before;
        edges.push(e);
    }
    edges.reverse();
    Some(edges)
}

fn restriction_from_relation(
    net: &StreetNetwork,
    members: &MembersPresent,
    ways: &HashMap<i64, Vec<i64>>,
    vertex_of: &dyn Fn(i64) -> Option<u32>,
    rel: &Relation,
) -> Option<TurnRestriction> {
    let kind = rel.tags.get("restriction")?;
    let only = if kind.starts_with("no_") {
        false
    } else if kind.starts_with("only_") {
        true
    } else {
        return None;
    };
    let mut from = None;
    let mut to = None;
    let mut via = Vec::new();
    for m in &rel.members {
        match m.role {
            Role::From => {
                if from.is_some() || m.kind != MemberKind::Way {
                    return None;
                }
                from = Some(m);
            }
            Role::To => {
                if to.is_some() || m.kind != MemberKind::Way {
                    return None;
                }
                to = Some(m);
            }
            Role::Via => via.push(m),
            Role::Other => {}
        }
        // every way and node member must exist in the file
        let present = match m.kind {
            MemberKind::Way => members.ways.binary_search(&m.id).is_ok(),
            MemberKind::Node => members.nodes.binary_search(&m.id).is_ok(),
            MemberKind::Relation => true,
        };
        if !present {
            return None;
        }
    }
    let (from, to) = (from?, to?);
    if via.is_empty() {
        return None;
    }
    let via_ways = via.iter().any(|m| m.kind == MemberKind::Way);
    let via_nodes = via.iter().any(|m| m.kind == MemberKind::Node);
    if via.iter().any(|m| m.kind == MemberKind::Relation)
        || (via_ways && via_nodes)
        || (via_nodes && via.len() > 1)
    {
        return None;
    }

    if via_nodes {
        let v = vertex_of(via[0].id)? as usize;
        let from_edge = unique_edge_of_way(net, net.in_edges(v), from.id).ok()?;
        let to_edge = unique_edge_of_way(net, net.out_edges(v), to.id).ok()?;
        return Some(TurnRestriction {
            relation: rel.id,
            only,
            from_edge: from_edge?,
            via_edges: Vec::new(),
            to_edge: to_edge?,
        });
    }

    // Via ways: find the unique node path from the from-way through the via
    // ways to the to-way. Ways that are not routable have no edges, so the
    // restriction is dropped as R5 eventually does. The search gives up past
    // MAX_VIA_PATHS partial paths.
    let from_way = ways.get(&from.id)?;
    let to_way = ways.get(&to.id)?;
    let via_ids: Vec<i64> = via.iter().map(|m| m.id).collect();
    let via_way_nodes: Vec<&[i64]> = via_ids
        .iter()
        .map(|id| ways.get(id).map(Vec::as_slice))
        .collect::<Option<_>>()?;

    let mut nodes: Vec<Vec<i64>> = Vec::new();
    let mut paths: Vec<Vec<i64>> = Vec::new();
    for &node in from_way {
        for (pos, vn) in via_way_nodes.iter().enumerate() {
            for &via_node in *vn {
                if node == via_node {
                    if nodes.len() == MAX_VIA_PATHS {
                        return None;
                    }
                    nodes.push(vec![node]);
                    paths.push(vec![via_ids[pos]]);
                }
            }
        }
    }
    for round in 0..via.len() - 1 {
        let (prev_nodes, prev_paths) = (std::mem::take(&mut nodes), std::mem::take(&mut paths));
        for (pn, pw) in prev_nodes.iter().zip(&prev_paths) {
            let way = ways.get(&pw[round])?;
            for &node in way {
                for (pos, &via_id) in via_ids.iter().enumerate() {
                    if pw.contains(&via_id) {
                        continue;
                    }
                    for &via_node in via_way_nodes[pos] {
                        if via_node == node {
                            if nodes.len() == MAX_VIA_PATHS {
                                return None;
                            }
                            let mut nn = pn.clone();
                            nn.push(node);
                            let mut nw = pw.clone();
                            nw.push(via_id);
                            nodes.push(nn);
                            paths.push(nw);
                        }
                    }
                }
            }
        }
    }
    let mut path_nodes: Option<Vec<i64>> = None;
    let mut path_ways: &[i64] = &[];
    for (pn, pw) in nodes.iter().zip(&paths) {
        let final_way = ways.get(pw.last()?)?;
        for &node in final_way {
            for &to_node in to_way {
                if node == to_node {
                    if path_nodes.is_some() {
                        return None; // ambiguous
                    }
                    let mut p = pn.clone();
                    p.push(node);
                    path_nodes = Some(p);
                    path_ways = pw;
                }
            }
        }
    }
    let path_nodes = path_nodes?;

    let path: Vec<usize> = path_nodes
        .iter()
        .map(|&node| vertex_of(node).map(|v| v as usize))
        .collect::<Option<_>>()?;
    let from_edge = unique_edge_of_way(net, net.in_edges(path[0]), from.id).ok()??;
    let to_edge = unique_edge_of_way(net, net.out_edges(*path.last()?), to.id).ok()??;
    let mut via_edges = Vec::new();
    for (&way, ends) in path_ways.iter().zip(path.windows(2)) {
        via_edges.extend(edges_along(net, way, ends[0], ends[1])?);
    }
    Some(TurnRestriction {
        relation: rel.id,
        only,
        from_edge,
        via_edges,
        to_edge,
    })
}

/// Relations worth reading for the street network.
pub(crate) fn is_restriction(t: &[(&str, &str)]) -> bool {
    tag(t, "type") == Some("restriction")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::osm::pbf::{Extract, Tags, Way};
    use crate::street::build::network_from_extract;
    use crate::street::router::{street_seconds, Mode};

    const N: usize = 7;
    const C: usize = 3; // central row and column

    fn node(r: usize, c: usize) -> i64 {
        (1 + r * N + c) as i64
    }

    /// A 7 x 7 grid of two-way residential streets, nodes 1e-3 degrees apart
    /// near the equator. Row `r` is way `1000 + r` and column `c` way
    /// `2000 + c`, except the central row and column, which are split at the
    /// centre as OSM usually does around a restricted junction: row 3 is
    /// `1003` (west half) and `1103` (east half), column 3 is `2003` (rows
    /// 0-3) and `2103` (rows 3-6).
    fn grid(relations: Vec<Relation>) -> Extract {
        let tags = || Tags(vec![("highway".into(), "residential".into())]);
        let way = |id: i64, nodes: Vec<i64>| Way {
            id,
            tags: tags(),
            nodes,
        };
        let mut ways = Vec::new();
        for r in 0..N {
            let row: Vec<i64> = (0..N).map(|c| node(r, c)).collect();
            if r == C {
                ways.push(way(1003, row[..=C].to_vec()));
                ways.push(way(1103, row[C..].to_vec()));
            } else {
                ways.push(way(1000 + r as i64, row));
            }
        }
        for c in 0..N {
            let col: Vec<i64> = (0..N).map(|r| node(r, c)).collect();
            if c == C {
                ways.push(way(2003, col[..=C].to_vec()));
                ways.push(way(2103, col[C..].to_vec()));
            } else {
                ways.push(way(2000 + c as i64, col));
            }
        }
        let node_ids: Vec<i64> = (0..N * N).map(|i| 1 + i as i64).collect();
        let lat = node_ids
            .iter()
            .map(|&i| (((i - 1) as usize / N) * 10_000) as i32)
            .collect();
        let lon = node_ids
            .iter()
            .map(|&i| (((i - 1) as usize % N) * 10_000) as i32)
            .collect();
        let mut member_ways_present: Vec<i64> = ways.iter().map(|w| w.id).collect();
        member_ways_present.sort_unstable();
        Extract {
            ref_counts: vec![2; node_ids.len()], // every node is an intersection
            member_nodes_present: node_ids.clone(),
            member_ways_present,
            node_ids,
            lat,
            lon,
            ways,
            relations,
            node_tags: Vec::new(),
            pois: Vec::new(),
        }
    }

    fn restriction(kind: &str, from: i64, via_node: i64, to: i64) -> Relation {
        Relation {
            id: 1,
            tags: Tags(vec![
                ("type".into(), "restriction".into()),
                ("restriction".into(), kind.into()),
            ]),
            members: vec![
                Member {
                    kind: MemberKind::Way,
                    id: from,
                    role: "from".into(),
                },
                Member {
                    kind: MemberKind::Node,
                    id: via_node,
                    role: "via".into(),
                },
                Member {
                    kind: MemberKind::Way,
                    id: to,
                    role: "to".into(),
                },
            ],
        }
    }

    /// Car seconds from a point on row 3 west of the centre to a point on
    /// column 3 south of it (lower latitude): the direct route turns at the
    /// centre from 1003 onto 2003.
    fn car_seconds(relations: Vec<Relation>) -> i64 {
        let net = network_from_extract(grid(relations));
        let on_row = (C as f64 * 1e-3 + 2e-5, 1.0 * 1e-3 + 3e-4);
        let on_col = (1.0 * 1e-3 + 3e-4, C as f64 * 1e-3 + 2e-5);
        street_seconds(&net, on_row, on_col, Mode::Car).expect("reachable")
    }

    #[test]
    fn only_restrictions_become_no_restrictions_backwards() {
        let net = network_from_extract(grid(vec![
            restriction("only_straight_on", 1003, node(C, C), 1103),
            restriction("no_left_turn", 1003, node(C, C), 2103),
        ]));
        assert_eq!(net.restrictions.len(), 2);
        let only = net.restrictions.at(0);
        assert!(only.only);
        // from 1003 into the centre: every other way out (back along 1003,
        // 2003, 2103), as no_ restrictions with no via edge; then the no_
        // restriction itself
        let rev = &net.reverse_restrictions;
        assert_eq!(rev.len(), 4);
        let mut ways: Vec<i64> = rev
            .iter()
            .take(3)
            .map(|r| {
                assert!(!r.only && r.via_edges.is_empty() && r.from_edge == only.from_edge);
                net.pair_way[r.to_edge as usize / 2]
            })
            .collect();
        ways.sort_unstable();
        assert_eq!(ways, vec![1003, 2003, 2103]);
        assert_eq!(rev.at(3), net.restrictions.at(1));
    }

    #[test]
    fn via_node_restrictions_are_built() {
        let net = network_from_extract(grid(vec![restriction(
            "no_right_turn",
            1003,
            node(C, C),
            2003,
        )]));
        assert_eq!(net.restrictions.len(), 1);
        let r = net.restrictions.at(0);
        assert!(!r.only && r.via_edges.is_empty());
        assert_eq!(net.pair_way[r.from_edge as usize / 2], 1003);
        assert_eq!(net.pair_way[r.to_edge as usize / 2], 2003);
        assert_eq!(
            net.edge_to(r.from_edge as usize),
            net.edge_from(r.to_edge as usize)
        );
        assert!(
            net.edge_flags[r.from_edge as usize] & crate::street::flags::RESTRICTION_START != 0
        );
    }

    #[test]
    fn ambiguous_or_incomplete_relations_are_dropped() {
        // way 1002 runs through node (2, 3): two incoming edges, ambiguous
        let net = network_from_extract(grid(vec![restriction(
            "no_left_turn",
            1002,
            node(2, C),
            2003,
        )]));
        assert!(net.restrictions.is_empty());
        // not a no_/only_ restriction
        let net = network_from_extract(grid(vec![restriction("give_way", 1003, node(C, C), 2003)]));
        assert!(net.restrictions.is_empty());
        // a member missing from the file
        let mut ex = grid(vec![restriction("no_right_turn", 1003, node(C, C), 2003)]);
        ex.member_nodes_present.retain(|&i| i != node(C, C));
        assert!(network_from_extract(ex).restrictions.is_empty());
    }

    fn via_way_restriction(id: i64, from: i64, via: &[i64], to: i64) -> Relation {
        let way = |id: i64, role: &str| Member {
            kind: MemberKind::Way,
            id,
            role: role.into(),
        };
        let mut members = vec![way(from, "from")];
        members.extend(via.iter().map(|&v| way(v, "via")));
        members.push(way(to, "to"));
        Relation {
            id,
            tags: Tags(vec![
                ("type".into(), "restriction".into()),
                ("restriction".into(), "no_u_turn".into()),
            ]),
            members,
        }
    }

    /// R5 reverses the via edges of a `no_` restriction with two or more of
    /// them in place on each check of a reverse car search, and forward
    /// searches then read them reversed (`Router::via_fresh`).
    #[test]
    fn reversed_via_edges_change_forward_searches() {
        use crate::street::p2p::{Req, Router};
        use std::collections::HashMap;
        let mut net = network_from_extract(grid(Vec::new()));
        let vertex = |r: usize, c: usize| {
            (0..net.v_lat.len())
                .find(|&v| {
                    net.v_lat[v] == (r * 10_000) as i32 && net.v_lon[v] == (c * 10_000) as i32
                })
                .unwrap()
        };
        let edge = |a: usize, b: usize| {
            (0..net.edge_flags.len())
                .find(|&e| net.edge_from(e) == a && net.edge_to(e) == b)
                .unwrap() as u32
        };
        // eastbound along row 3: no going straight from column 0 to 4
        let e: Vec<u32> = (0..4)
            .map(|c| edge(vertex(C, c), vertex(C, c + 1)))
            .collect();
        let r = TurnRestriction {
            relation: 7,
            only: false,
            from_edge: e[0],
            via_edges: vec![e[1], e[2]],
            to_edge: e[3],
        };
        net.restrictions.push(r.rule());
        net.reverse_restrictions.push(r.rule());
        net.restriction_starts = vec![[e[0], 0]].into();
        net.edge_flags[e[0] as usize] |= crate::street::flags::RESTRICTION_START;
        // (two via ways, which the grid has as one)
        let way = std::mem::replace(&mut net.pair_way[e[2] as usize / 2], 9);
        let mut scratch = Vec::new();
        let on = |c: f64| (C as f64 * 1e-3, c * 1e-3);
        let split = |p: (f64, f64), scratch: &mut Vec<u32>| {
            crate::street::link::find_split(&net, p.0, p.1, Mode::Car, scratch).unwrap()
        };
        let (o, d) = (split(on(0.5), &mut scratch), split(on(3.5), &mut scratch));
        let seconds = |net: &StreetNetwork, fresh: Option<HashMap<u64, bool>>| {
            let mut router = Router::new(net, Mode::Car, Req::new(3.6, 12.0, 2), false);
            router.time_limit = 3600;
            router.via_fresh = fresh;
            router.set_origin_split(o);
            router.set_destination(d);
            router.route();
            let last = router.final_state(&d).unwrap();
            (router.states[last as usize].dur, router.via_used.clone())
        };
        let (built, used) = seconds(&net, Some(HashMap::new()));
        assert_eq!(seconds(&net, None).0, built);
        // the restriction's array reversed: the straight way is open
        let (reversed, used_rev) = seconds(&net, Some(HashMap::from([(7, true)])));
        assert!(reversed < built, "{reversed} {built}");
        // the checks whose outcome depends on the order were recorded
        assert!(used.iter().all(|&b| !b) && !used.is_empty());
        assert!(used_rev.iter().all(|&b| b) && !used_rev.is_empty());
        // a reverse search reverses the array on every check
        let back = |net: &StreetNetwork, fresh, choices| {
            let mut back = Router::new(net, Mode::Car, Req::new(3.6, 12.0, 2), true);
            back.time_limit = 3600;
            (back.via_fresh, back.via_choices) = (fresh, choices);
            assert!(back.set_egress_origin(d));
            back.route();
            let to: Vec<_> = back.states.iter().map(|s| (s.vertex, s.dur)).collect();
            (to, back.via_fresh, back.via_used, back.unsupported)
        };
        let reversing = back(&net, Some(HashMap::new()), None);
        assert!(reversing.1.unwrap().contains_key(&7));
        let stated = back(&net, None, Some(Vec::new()));

        // but not one of a via way that is cut in two edges, which every
        // search reads as it is stated, whatever ran before
        net.pair_way[e[2] as usize / 2] = way;
        for fresh in [None, Some(HashMap::new()), Some(HashMap::from([(7, true)]))] {
            assert_eq!(seconds(&net, fresh.clone()), (built, Vec::new()));
            let of_one_way = back(&net, fresh.clone(), None);
            assert_eq!(of_one_way, (stated.0.clone(), fresh, Vec::new(), None));
        }
    }

    /// The ways a restriction goes along, edge by edge, each of which starts
    /// where the one before ends.
    fn ways_along(net: &StreetNetwork, r: Rule) -> Vec<i64> {
        let along = r.along();
        for w in along.windows(2) {
            assert_eq!(net.edge_to(w[0] as usize), net.edge_from(w[1] as usize));
        }
        let ways = along.iter().map(|&e| net.pair_way[e as usize / 2]);
        ways.collect()
    }

    #[test]
    fn via_way_restrictions_are_built() {
        let mut ex = grid(vec![
            via_way_restriction(1, 1003, &[2103], 5000),
            // both orders of the two via ways reach the to-way: ambiguous
            via_way_restriction(2, 1003, &[2103, 2003], 1103),
            // the way out is where the way in is: not by the via way
            via_way_restriction(3, 1003, &[2103], 1103),
        ]);
        // a street on from the end of 2103
        ex.ways.push(Way {
            id: 5000,
            tags: Tags(vec![("highway".into(), "residential".into())]),
            nodes: vec![node(N - 1, C), node(N - 2, C - 1)],
        });
        ex.member_ways_present.push(5000);
        let net = network_from_extract(ex);
        assert_eq!(net.restrictions.len(), 1);
        let r = net.restrictions.at(0);
        // the streets across cut 2103 in three
        let ways = vec![1003, 2103, 2103, 2103, 5000];
        assert_eq!((r.relation, ways_along(&net, r)), (1, ways));
    }

    /// From row 3, west of the centre, south by a via way of `blocks`
    /// blocks, drawn southwards or northwards, and west again by the row
    /// where it ends, or straight on: the car seconds of both trips.
    fn round_the_block(kind: Option<&str>, blocks: usize, southwards: bool) -> (i64, i64) {
        let mut rule = via_way_restriction(1, 1003, &[3001], 3002);
        rule.tags.0[1].1 = kind.unwrap_or_default().into();
        let mut ex = grid(kind.map(|_| rule).into_iter().collect());
        let row = C - blocks;
        let mut way = |id: i64, mut nodes: Vec<i64>, backwards: bool| {
            if backwards {
                nodes.reverse();
            }
            let tags = Tags(vec![("highway".into(), "residential".into())]);
            ex.ways.push(Way { id, tags, nodes });
            ex.member_ways_present.push(id);
        };
        way(3001, (row..=C).map(|r| node(r, C)).collect(), southwards);
        way(3002, (0..=C).map(|c| node(row, c)).collect(), false);
        way(3003, (C..N).map(|c| node(row, c)).collect(), false);
        ex.ways.retain(|w| w.id != 1000 + row as i64);
        let shorter = ex.ways.iter_mut().find(|w| w.id == 2003).unwrap();
        shorter.nodes.truncate(row + 1);
        let net = network_from_extract(ex);
        if kind.is_some() {
            let mut ways = vec![3001; blocks + 2];
            (ways[0], ways[blocks + 1]) = (1003, 3002);
            assert_eq!(ways_along(&net, net.restrictions.at(0)), ways);
            for r in net.reverse_restrictions.iter() {
                ways_along(&net, r);
            }
        }
        let from = (C as f64 * 1e-3 + 2e-5, (C as f64 - 0.1) * 1e-3);
        let back = (row as f64 * 1e-3 + 2e-5, (C as f64 - 0.2) * 1e-3);
        let on = (C as f64 * 1e-3 + 2e-5, (C as f64 + 0.4) * 1e-3);
        let seconds = |to| street_seconds(&net, from, to, Mode::Car).expect("reachable");
        (seconds(back), seconds(on))
    }

    /// A via way that the streets across cut in several edges restricts as
    /// one of a single edge does.
    #[test]
    fn via_ways_cut_by_other_streets_restrict() {
        for blocks in 1..=C {
            for southwards in [false, true] {
                let trips = |kind| round_the_block(kind, blocks, southwards);
                let free = trips(None);
                let no = trips(Some("no_u_turn"));
                assert!(no.0 > free.0 && no.1 == free.1, "{no:?} {free:?}");
                let only = trips(Some("only_u_turn"));
                assert!(only.0 == free.0 && only.1 > free.1, "{only:?} {free:?}");
            }
        }
    }

    /// Via ways that all share the same two nodes chain in every order: the
    /// search stops at its bound and the relation is dropped (R5 finds it
    /// ambiguous, after enumerating 12! orderings).
    #[test]
    fn pathological_via_ways_are_dropped_quickly() {
        let k = 12;
        let via: Vec<i64> = (0..k).map(|i| 5000 + i).collect();
        let mut ex = grid(vec![via_way_restriction(1, 1003, &via, 2000)]);
        for &id in &via {
            ex.ways.push(Way {
                id,
                tags: Tags(vec![("highway".into(), "residential".into())]),
                nodes: vec![node(C, 0), node(C, 1)],
            });
            ex.member_ways_present.push(id);
        }
        ex.member_ways_present.sort_unstable();
        let t = std::time::Instant::now();
        let net = network_from_extract(ex);
        assert!(net.restrictions.is_empty());
        assert!(t.elapsed().as_secs() < 5, "{:?}", t.elapsed());
    }

    #[test]
    fn restrictions_force_a_detour_only_where_they_apply() {
        let free = car_seconds(vec![]);
        // forbidding the turn the direct route takes costs a detour
        let no_turn = car_seconds(vec![restriction("no_right_turn", 1003, node(C, C), 2003)]);
        assert!(no_turn > free, "{no_turn} > {free}");
        // "only straight on" forbids it too
        let only = car_seconds(vec![restriction(
            "only_straight_on",
            1003,
            node(C, C),
            1103,
        )]);
        assert!(only > free, "{only} > {free}");
        // a restriction on another turn changes nothing
        let other = car_seconds(vec![restriction("no_left_turn", 1003, node(C, C), 2103)]);
        assert_eq!(other, free);
        // an "only" restriction that the direct route obeys changes nothing
        let obeyed = car_seconds(vec![restriction("only_right_turn", 1003, node(C, C), 2003)]);
        assert_eq!(obeyed, free);
    }
}
