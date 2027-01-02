//! The street network in a saved network, written and read here.
//!
//! In formats 1 to 3 it is three sections: the arrays of vertices and edges,
//! the spatial index, and the turn restrictions with the slope factors.
//! Made again when reading, from the saved arrays and exactly as the build
//! makes them: the lists of edges leaving and entering each vertex and the
//! list of the edges on which a restriction starts.
//!
//! Format 4 has everything as it is in memory, those lists too, so that
//! nothing is made when it is opened: `VERT`, `EDGE`, `GEOM`, `ADJC`, `SIDX`
//! (the same as in the others), `TURN` and `SLOP`.
//!
//! In both, the spatial index is saved because its cells keep the order in
//! which edges were split while building, which the arrays alone do not give
//! back. Not saved: the contraction hierarchies and grid links kept by
//! earlier calls, which a network read back makes again when it first needs
//! them. The names of the streets, their features and the car hierarchy,
//! when the network has them, are sections of their own at the end of the
//! file (`street/names.rs`, `street/features.rs`,
//! `street/car_hierarchy/saved.rs`).

use super::flags::RESTRICTION_START;
use super::link::EdgeIndex;
use super::restrictions::{Restrictions, Rule};
use super::StreetNetwork;
use crate::flat::Flat;
use crate::saved::io::{all_below, Bad, Read, Sink, Source};

/// The section of vertices and edges of formats 1 to 3.
pub(crate) fn save_arrays(net: &StreetNetwork, to: &mut Sink) {
    to.vec(&net.v_lat);
    to.vec(&net.v_lon);
    to.vec(&net.v_flags);
    to.vec(&net.pair_from);
    to.vec(&net.pair_to);
    to.vec(&net.pair_length_mm);
    to.vec(&net.pair_way);
    to.vec(&net.pair_class);
    save_envelope(net, to);
    to.column(net.pair_geom.len(), net.pair_geom.iter().map(|g| g[0]));
    to.column(net.pair_geom.len(), net.pair_geom.iter().map(|g| g[1]));
    to.column(net.geom.len(), net.geom.iter().map(|g| g[0]));
    to.column(net.geom.len(), net.geom.iter().map(|g| g[1]));
    to.vec(&net.pair_in_brad);
    to.vec(&net.pair_out_brad);
    to.vec(&net.edge_flags);
    to.vec(&net.edge_speed_cms);
}

fn save_envelope(net: &StreetNetwork, to: &mut Sink) {
    to.bool(net.envelope.is_some());
    let (a, b, c, d) = net.envelope.unwrap_or_default();
    to.vec(&[a, b, c, d]);
}

/// The section of the spatial index, in every format.
pub(crate) fn save_index(net: &StreetNetwork, to: &mut Sink) {
    net.index.save(to);
}

/// The section of turn restrictions and elevation of formats 1 to 3.
pub(crate) fn save_rules(net: &StreetNetwork, to: &mut Sink) {
    for list in [&net.restrictions, &net.reverse_restrictions] {
        to.vec(&list.relation);
        to.vec(&list.only);
        to.vec(&list.from_edge);
        to.vec(&list.to_edge);
        to.offsets(list.len(), list.iter().map(|r| r.via_edges.len()));
        to.vec(&list.via);
    }
    save_slopes(net, to);
}

/// `VERT`: the vertices, and the box of the streets.
pub(crate) fn save_vertices(net: &StreetNetwork, to: &mut Sink) {
    to.vec(&net.v_lat);
    to.vec(&net.v_lon);
    to.vec(&net.v_flags);
    save_envelope(net, to);
}

/// `EDGE`: the edges, but for their geometry.
pub(crate) fn save_edges(net: &StreetNetwork, to: &mut Sink) {
    to.vec(&net.pair_from);
    to.vec(&net.pair_to);
    to.vec(&net.pair_length_mm);
    to.vec(&net.pair_way);
    to.vec(&net.pair_class);
    to.vec(&net.pair_in_brad);
    to.vec(&net.pair_out_brad);
    to.vec(&net.edge_flags);
    to.vec(&net.edge_speed_cms);
}

/// `GEOM`: the points of the edges between their ends.
pub(crate) fn save_geometry(net: &StreetNetwork, to: &mut Sink) {
    to.vec(&net.pair_geom);
    to.vec(&net.geom);
}

/// `ADJC`: the edges leaving and entering each vertex.
pub(crate) fn save_adjacency(net: &StreetNetwork, to: &mut Sink) {
    to.vec(&net.out_offsets);
    to.vec(&net.out_edges);
    to.vec(&net.in_offsets);
    to.vec(&net.in_edges);
}

/// `TURN`: the turn restrictions, and on which edges they start.
pub(crate) fn save_turns(net: &StreetNetwork, to: &mut Sink) {
    for list in [&net.restrictions, &net.reverse_restrictions] {
        to.vec(&list.relation);
        to.vec(&list.only);
        to.vec(&list.from_edge);
        to.vec(&list.to_edge);
        to.vec(&list.via_offsets);
        to.vec(&list.via);
    }
    to.vec(&net.restriction_starts);
}

/// `SLOP`: the elevation model, the slope factors and the warnings of the
/// elevation raster.
pub(crate) fn save_slopes(net: &StreetNetwork, to: &mut Sink) {
    to.vec(net.elevation.name().as_bytes());
    to.vec(&net.edge_slope);
    let w = &net.elevation_warnings;
    to.strings(w.len(), w.iter().map(String::as_str));
}

/// The vertices and edges, until the rest of the streets is read.
#[derive(Default)]
pub(crate) struct Arrays {
    v_lat: Flat<i32>,
    v_lon: Flat<i32>,
    v_flags: Flat<u8>,
    pair_from: Flat<u32>,
    pair_to: Flat<u32>,
    pair_length_mm: Flat<i32>,
    pair_way: Flat<i64>,
    pair_class: Flat<u8>,
    envelope: Option<(i32, i32, i32, i32)>,
    pair_geom: Flat<[u32; 2]>,
    geom: Flat<[i32; 2]>,
    pair_in_brad: Flat<i8>,
    pair_out_brad: Flat<i8>,
    edge_flags: Flat<u32>,
    edge_speed_cms: Flat<i16>,
}

fn load_envelope(from: &mut Source) -> Read<Option<(i32, i32, i32, i32)>> {
    let there = from.bool()?;
    let e: Vec<i32> = from.vec_of(4, "envelope")?;
    Ok(there.then_some((e[0], e[1], e[2], e[3])))
}

/// Read the section of vertices and edges of formats 1 to 3: an error
/// unless [`Arrays::check`] finds none.
pub(crate) fn load_arrays(from: &mut Source) -> Read<Arrays> {
    let mut a = Arrays {
        v_lat: from.flat()?,
        ..Arrays::default()
    };
    let nv = a.v_lat.len();
    a.v_lon = from.flat_of(nv, "vertex longitudes")?;
    a.v_flags = from.flat_of(nv, "vertex flags")?;
    a.pair_from = from.flat()?;
    let np = a.pair_from.len();
    a.pair_to = from.flat_of(np, "edge ends")?;
    a.pair_length_mm = from.flat_of(np, "edge lengths")?;
    a.pair_way = from.flat_of(np, "edge ways")?;
    a.pair_class = from.flat_of(np, "edge classes")?;
    a.envelope = load_envelope(from)?;
    let starts: Vec<u32> = from.vec_of(np, "edge geometry")?;
    let ends: Vec<u32> = from.vec_of(np, "edge geometry")?;
    a.pair_geom = starts.iter().zip(&ends).map(|(&a, &b)| [a, b]).collect();
    drop((starts, ends));
    let lats: Vec<i32> = from.vec()?;
    let lons: Vec<i32> = from.vec_of(lats.len(), "edge geometry points")?;
    a.geom = lats.iter().zip(&lons).map(|(&a, &b)| [a, b]).collect();
    drop((lats, lons));
    a.pair_in_brad = from.flat_of(np, "edge bearings")?;
    a.pair_out_brad = from.flat_of(np, "edge bearings")?;
    a.load_edge_columns(from)?;
    from.end()?;
    a.check_counts()?;
    a.check()?;
    Ok(a)
}

/// An error unless so many vertices and pairs of edges can be numbered: with
/// an `i32`, as some searches hold them, which have a negative one for no
/// vertex or edge.
fn check_counts(vertices: usize, pairs: usize) -> Read<()> {
    if vertices > i32::MAX as usize {
        return Err(format!("streets: {vertices} vertices"));
    }
    // (the edges of pair `k` are `2 * k` and `2 * k + 1`; there is room for
    // sixty times those of Brazil)
    if pairs > (i32::MAX / 2) as usize {
        return Err(format!("streets: {pairs} edge pairs"));
    }
    Ok(())
}

impl Arrays {
    pub(crate) fn n_pairs(&self) -> usize {
        self.pair_from.len()
    }

    pub(crate) fn load_vertices(from: &mut Source) -> Read<Arrays> {
        let v_lat: Flat<i32> = from.flat()?;
        let nv = v_lat.len();
        let a = Arrays {
            v_lat,
            v_lon: from.flat_of(nv, "vertex longitudes")?,
            v_flags: from.flat_of(nv, "vertex flags")?,
            envelope: load_envelope(from)?,
            ..Arrays::default()
        };
        from.end()?;
        Ok(a)
    }

    pub(crate) fn load_edges(&mut self, from: &mut Source) -> Read<()> {
        self.pair_from = from.flat()?;
        let np = self.pair_from.len();
        self.pair_to = from.flat_of(np, "edge ends")?;
        self.pair_length_mm = from.flat_of(np, "edge lengths")?;
        self.pair_way = from.flat_of(np, "edge ways")?;
        self.pair_class = from.flat_of(np, "edge classes")?;
        self.pair_in_brad = from.flat_of(np, "edge bearings")?;
        self.pair_out_brad = from.flat_of(np, "edge bearings")?;
        self.load_edge_columns(from)?;
        from.end()?;
        self.check_counts()
    }

    fn load_edge_columns(&mut self, from: &mut Source) -> Read<()> {
        let n_edges = self.n_pairs().checked_mul(2).ok_or("too many edges")?;
        self.edge_flags = from.flat_of(n_edges, "edge flags")?;
        self.edge_speed_cms = from.flat_of(n_edges, "edge speeds")?;
        Ok(())
    }

    /// The last of the three sections of the arrays in format 4.
    pub(crate) fn load_geometry(&mut self, from: &mut Source) -> Read<()> {
        self.pair_geom = from.flat_of(self.n_pairs(), "edge geometry")?;
        self.geom = from.flat()?;
        from.end()?;
        if from.checks() {
            self.check()?;
        }
        Ok(())
    }

    fn check_counts(&self) -> Read<()> {
        check_counts(self.v_lat.len(), self.n_pairs())
    }

    /// An error unless every edge joins two vertices that exist, has its
    /// geometry inside the saved points and takes a time that makes sense.
    fn check(&self) -> Read<()> {
        let nv = self.v_lat.len();
        all_below(&self.pair_from, nv, "edge starts")?;
        all_below(&self.pair_to, nv, "edge ends")?;
        if self.pair_length_mm.iter().any(|&l| l < 0) {
            return Err("edge lengths: a negative length".to_string());
        }
        if self.pair_geom.iter().any(|[a, b]| a > b) {
            return Err("edge geometry: a range that ends before it starts".to_string());
        }
        let n = self.geom.len();
        if let Some([_, end]) = self.pair_geom.iter().find(|g| g[1] as usize > n) {
            return Err(format!("edge geometry: index {end} of {}", n + 1));
        }
        // differences of coordinates are taken in 32 bits: no two points of
        // the network may be 2^31 units (214.7 degrees) apart or more
        for (what, ends, i) in [
            ("latitudes", &self.v_lat, 0),
            ("longitudes", &self.v_lon, 1),
        ] {
            let inner = self.geom.iter().map(|g| g[i]);
            let all = || ends.iter().copied().chain(inner.clone()).map(i64::from);
            if let (Some(lo), Some(hi)) = (all().min(), all().max()) {
                if hi - lo > i64::from(i32::MAX) {
                    return Err(format!("streets: {what} more than 2^31 units apart"));
                }
            }
        }
        // a car's time on an edge is its length over its speed
        let mut edges = self.edge_flags.iter().zip(&self.edge_speed_cms);
        if edges.any(|(flags, &speed)| flags & super::flags::ALLOWS_CAR != 0 && speed <= 0) {
            return Err("edge speeds: a speed of 0 or less on an edge open to cars".to_string());
        }
        Ok(())
    }
}

/// Read the section of the spatial index of a network of `n_pairs` pairs.
pub(crate) fn load_index(from: &mut Source, n_pairs: usize) -> Read<EdgeIndex> {
    let index = EdgeIndex::load(from, n_pairs)?;
    from.end()?;
    Ok(index)
}

/// The edges leaving and entering each vertex: of each, where the edges of
/// each vertex start and the edges.
pub(crate) struct Adjacency {
    out_offsets: Flat<u32>,
    out_edges: Flat<u32>,
    in_offsets: Flat<u32>,
    in_edges: Flat<u32>,
}

impl Adjacency {
    /// Read the lists of the streets of `arrays`: an error unless they are
    /// those that `build::build_adjacency` makes.
    pub(crate) fn load(from: &mut Source, arrays: &Arrays) -> Read<Adjacency> {
        let what = "edges by vertex";
        // (a network of nothing has no lists at all)
        let n_offsets = match arrays.v_lat.len() {
            0 => 0,
            nv => nv + 1,
        };
        let n_edges = 2 * arrays.n_pairs();
        let lists = Adjacency {
            out_offsets: from.flat_of(n_offsets, what)?,
            out_edges: from.flat_of(n_edges, what)?,
            in_offsets: from.flat_of(n_offsets, what)?,
            in_edges: from.flat_of(n_edges, what)?,
        };
        from.end()?;
        if from.checks() && n_offsets > 0 {
            // which vertex an edge is listed at
            let end_of = |e: usize, other: bool| match (e % 2 == 0) != other {
                true => arrays.pair_from[e / 2],
                false => arrays.pair_to[e / 2],
            };
            for (offsets, edges, other) in [
                (&lists.out_offsets, &lists.out_edges, false),
                (&lists.in_offsets, &lists.in_edges, true),
            ] {
                all_below(edges, n_edges, what)?;
                if offsets[0] != 0
                    || offsets.windows(2).any(|w| w[0] > w[1])
                    || offsets[n_offsets - 1] as usize != n_edges
                {
                    return Err(format!("{what}: offsets out of order"));
                }
                // As many edges as there are, each at its own vertex and
                // none twice there: every edge once.
                for (v, w) in (0..).zip(offsets.windows(2)) {
                    let list = &edges[w[0] as usize..w[1] as usize];
                    if list.iter().any(|&e| end_of(e as usize, other) != v)
                        || list.windows(2).any(|w| w[0] >= w[1])
                    {
                        return Err(format!("{what}: an edge that is not one of its vertex"));
                    }
                }
            }
        }
        Ok(lists)
    }
}

/// The turn restrictions and where they start, until the last section of
/// the streets is read.
pub(crate) struct Turns {
    restrictions: Restrictions,
    reverse_restrictions: Restrictions,
    restriction_starts: Flat<[u32; 2]>,
}

const TURNS: &str = "turn restrictions";

/// A list of restrictions, whose offsets are read by `offsets`, given how
/// many restrictions there are.
fn load_restrictions<'a>(
    from: &mut Source<'a>,
    n_edges: usize,
    offsets: impl Fn(&mut Source<'a>, usize) -> Read<Flat<u32>>,
) -> Read<Restrictions> {
    let relation: Flat<i64> = from.flat()?;
    let n = relation.len();
    let list = Restrictions {
        relation,
        only: from.flat_of(n, TURNS)?,
        from_edge: from.flat_of(n, TURNS)?,
        to_edge: from.flat_of(n, TURNS)?,
        via_offsets: offsets(from, n)?,
        via: from.flat()?,
    };
    if from.checks() {
        if list.only.iter().any(|&b| b > 1) {
            return Err(format!("{TURNS}: a flag that is neither 0 nor 1"));
        }
        let off = &list.via_offsets;
        if off[0] != 0 || off.windows(2).any(|w| w[0] > w[1]) || off[n] as usize != list.via.len() {
            return Err(format!("{TURNS}: offsets out of order"));
        }
        for edges in [&list.from_edge, &list.to_edge, &list.via] {
            all_below(edges, n_edges, TURNS)?;
        }
    }
    Ok(list)
}

/// An error unless the restrictions agree with the marks of the edges and
/// with each other, as in every network that a build, a cut of its streets
/// or a scenario leaves:
///
/// - the edge that each starts on has the mark of it, without which a search
///   does not look for the restriction and a car makes the turn;
/// - those of reverse searches, which all forbid a turn, are those that
///   forbid one and, in the place of each that leaves only one, some of the
///   ones that `restrictions::remap` makes of it.
///
/// Not an error, as files that peabiru 0.1.10 wrote have them: a mark on an
/// edge that none starts on (the second part of a street that a stop cut),
/// which costs a look that finds nothing, and edges of a restriction that do
/// not follow one another (it is from before the cut). Nor is looked for an
/// edge that should be in the place of an `only_` restriction and is not:
/// which ones there were is told by what the edges allowed then.
fn check_turns(turns: &Turns, edge_flags: &[u32]) -> Read<()> {
    let unmarked = |&&e: &&u32| edge_flags[e as usize] & RESTRICTION_START == 0;
    if let Some(e) = turns.restrictions.from_edge.iter().find(unmarked) {
        return Err(format!(
            "{TURNS}: one starts on edge {e}, which is not marked so"
        ));
    }
    let mut reverse = turns.reverse_restrictions.iter().peekable();
    for r in turns.restrictions.iter() {
        if r.only {
            while reverse.next_if(|no| stands_for(no, &r)).is_some() {}
        } else if reverse.next() != Some(r) {
            return Err(not_the_same());
        }
    }
    match reverse.next() {
        None => Ok(()),
        Some(_) => Err(not_the_same()),
    }
}

fn not_the_same() -> Bad {
    format!("{TURNS}: those of reverse searches are not the same")
}

/// Whether `no` is one of the restrictions that stand for `only`, an `only_`
/// one, in reverse searches: from the same edge, along the first of its via
/// edges or all, onto another edge than its next one.
fn stands_for(no: &Rule, only: &Rule) -> bool {
    let n = no.via_edges.len();
    let next = only.via_edges.get(n).unwrap_or(&only.to_edge);
    !no.only
        && no.relation == only.relation
        && no.from_edge == only.from_edge
        && only.via_edges.starts_with(no.via_edges)
        && no.to_edge != *next
}

/// `TURN`, of a network of `n_edges` directed edges.
pub(crate) fn load_turns(from: &mut Source, n_edges: usize) -> Read<Turns> {
    let mut list = || {
        load_restrictions(from, n_edges, |from, n| {
            from.flat_of(n.saturating_add(1), TURNS)
        })
    };
    let (restrictions, reverse_restrictions) = (list()?, list()?);
    let restriction_starts: Flat<[u32; 2]> = from.flat_of(restrictions.len(), TURNS)?;
    from.end()?;
    if from.checks() && restriction_starts[..] != restrictions.starts() {
        return Err(format!("{TURNS}: not listed by the edge they start on"));
    }
    Ok(Turns {
        restrictions,
        reverse_restrictions,
        restriction_starts,
    })
}

/// Read the section of turn restrictions and elevation of formats 1 to 3
/// and put the street network together.
pub(crate) fn load_rules(
    arrays: Arrays,
    index: EdgeIndex,
    from: &mut Source,
) -> Read<StreetNetwork> {
    let n_edges = 2 * arrays.n_pairs();
    let mut list = || {
        load_restrictions(from, n_edges, |from, n| {
            let offsets: Vec<u64> = from.vec_of(n.saturating_add(1), TURNS)?;
            let small = |x| u32::try_from(x).map_err(|_| format!("{TURNS}: offsets out of order"));
            offsets.into_iter().map(small).collect()
        })
    };
    let (restrictions, reverse_restrictions) = (list()?, list()?);
    let turns = Turns {
        restriction_starts: restrictions.starts().into(),
        restrictions,
        reverse_restrictions,
    };
    load_slopes(arrays, None, index, turns, from)
}

/// Read what is left of the streets, the elevation, and put the street
/// network together; `adjacency` is made when it is not given.
pub(crate) fn load_slopes(
    arrays: Arrays,
    adjacency: Option<Adjacency>,
    index: EdgeIndex,
    turns: Turns,
    from: &mut Source,
) -> Read<StreetNetwork> {
    let n_edges = 2 * arrays.n_pairs();
    let name: Vec<u8> = from.vec()?;
    let elevation = std::str::from_utf8(&name)
        .ok()
        // the names as written, not in any case
        .and_then(|n| crate::Elevation::from_name(n).filter(|e| e.name() == n))
        .ok_or("an elevation model this version does not know")?;
    let edge_slope: Flat<f32> = from.flat()?;
    if !edge_slope.is_empty() && edge_slope.len() != n_edges {
        return Err(format!(
            "slope factors: {} values for {n_edges} edges",
            edge_slope.len()
        ));
    }
    let elevation_warnings = from.strings_any("elevation warnings")?;
    from.end()?;
    if from.checks() {
        check_turns(&turns, &arrays.edge_flags)?;
    }
    let make_lists = adjacency.is_none();
    let Adjacency {
        out_offsets,
        out_edges,
        in_offsets,
        in_edges,
    } = adjacency.unwrap_or_else(|| Adjacency {
        out_offsets: Flat::default(),
        out_edges: Flat::default(),
        in_offsets: Flat::default(),
        in_edges: Flat::default(),
    });
    let Turns {
        restrictions,
        reverse_restrictions,
        restriction_starts,
    } = turns;
    let Arrays {
        v_lat,
        v_lon,
        v_flags,
        pair_from,
        pair_to,
        pair_length_mm,
        pair_way,
        pair_class,
        envelope,
        pair_geom,
        geom,
        pair_in_brad,
        pair_out_brad,
        edge_flags,
        edge_speed_cms,
    } = arrays;
    // Every field by name: a field added to the network and not saved
    // does not compile here.
    let mut net = StreetNetwork {
        v_lat,
        v_lon,
        v_flags,
        pair_from,
        pair_to,
        pair_length_mm,
        pair_way,
        pair_class,
        envelope,
        pair_geom,
        geom,
        pair_in_brad,
        pair_out_brad,
        edge_flags,
        edge_speed_cms,
        out_offsets,
        out_edges,
        // read from its own section, at the end of the files that have it
        names: None,
        features: None,
        in_offsets,
        in_edges,
        index,
        restrictions,
        reverse_restrictions,
        restriction_starts,
        elevation,
        edge_slope,
        elevation_warnings,
        hierarchies: Default::default(),
        grid_links: Default::default(),
        // derived from the arrays on first use, as in a built network
        car_bound: Default::default(),
        // read from its own section, like the names
        car_hierarchy: None,
        // in the header of the file
        car_only: false,
    };
    // (a network of nothing, which no build gives, has no lists at all)
    if make_lists && net.n_vertices() > 0 {
        super::build::build_adjacency(&mut net);
    }
    Ok(net)
}

/// Whether two street networks hold the same data (the hierarchies and
/// grid links kept apart), for the tests of saving.
#[cfg(test)]
pub(crate) fn same(a: &StreetNetwork, b: &StreetNetwork) -> Result<(), &'static str> {
    macro_rules! same {
        ($($f:ident),*) => {$(
            if a.$f != b.$f {
                return Err(stringify!($f));
            }
        )*};
    }
    same!(
        v_lat,
        v_lon,
        v_flags,
        pair_from,
        pair_to,
        pair_length_mm,
        pair_way,
        pair_class,
        names,
        features,
        envelope,
        pair_geom,
        geom,
        pair_in_brad,
        pair_out_brad,
        edge_flags,
        edge_speed_cms,
        out_offsets,
        out_edges,
        in_offsets,
        in_edges,
        restrictions,
        reverse_restrictions,
        restriction_starts,
        elevation,
        elevation_warnings,
        car_hierarchy,
        car_only
    );
    if a.edge_slope.len() != b.edge_slope.len()
        || a.edge_slope
            .iter()
            .zip(&b.edge_slope)
            .any(|(x, y)| x.to_bits() != y.to_bits())
    {
        return Err("edge_slope");
    }
    let mut bytes = [Sink::default(), Sink::default()];
    a.index.save(&mut bytes[0]);
    b.index.save(&mut bytes[1]);
    let [x, y] = bytes;
    if x.into_bytes() != y.into_bytes() {
        return Err("index");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::check_counts;

    /// (A file that says so has gigabytes.)
    #[test]
    fn edges_have_numbers_that_an_i32_holds() {
        let most = (i32::MAX / 2) as usize;
        assert!(i32::try_from(2 * most - 1).is_ok());
        assert!(check_counts(most, most).is_ok());
        assert_eq!(
            check_counts(most, most + 1).unwrap_err(),
            "streets: 1073741824 edge pairs"
        );
        assert!(check_counts(i32::MAX as usize, 0).is_ok());
        assert!(check_counts(i32::MAX as usize + 1, 0).is_err());
    }
}
