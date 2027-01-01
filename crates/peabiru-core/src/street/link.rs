//! Linking points to the street network (R5 `Split.find`).

use super::bearing::Bearing;
use super::flags::*;
use super::geom::{java_int, segment_fraction, FIXED_FACTOR};
use super::StreetNetwork;
use crate::flat::Flat;
use crate::osm::ids::IdSet;
use crate::osm::par;
use std::collections::HashMap;

/// First and fallback search radii in metres (R5 `INITIAL_LINK_RADIUS_METERS`,
/// `LINK_RADIUS_METERS`).
pub const INITIAL_LINK_RADIUS_M: f64 = 300.0;
pub const LINK_RADIUS_M: f64 = 1600.0;
const METERS_PER_DEGREE_LAT: f64 = 111_111.111;

/// How much farther than the nearest street that of a moving car may be, in
/// standard deviations of the point and in metres ([`find_split_moving`]).
/// Chosen on points beside the streets of Chile and Helsinki with errors of
/// 5, 10 and 15 metres, and bearings exact and with errors of 20 degrees:
/// with twice the accuracy fewer are put on their street, and four times
/// changes little. The cost of a difference of 90 degrees was chosen with
/// it: a larger one is better for exact bearings, and with errors puts more
/// points on another street that the nearest was right for.
const FARTHER: f64 = 3.0;
const FARTHEST_M: f64 = 100.0;

/// Where a point meets the network: a position along a forward edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Split {
    /// Forward (even) edge index.
    pub edge: u32,
    /// From and to vertex of that edge.
    pub vertex0: u32,
    pub vertex1: u32,
    /// Distance along the edge from `vertex0` and to `vertex1`, millimetres.
    pub distance0_mm: i32,
    pub distance1_mm: i32,
    /// Off-street distance from the point to the edge, millimetres.
    pub distance_to_edge_mm: i32,
    /// Segment of the edge geometry holding the split, and the split point
    /// (fixed-point), used when a split cuts the edge in two.
    pub seg: u32,
    pub fixed_lat: i32,
    pub fixed_lon: i32,
}

/// Uniform grid over forward-edge bounding boxes, in fixed-point degrees,
/// storing only the cells that hold a pair (memory follows the network, not
/// the area of its bounding box).
#[derive(Debug, Clone, Default)]
pub struct EdgeIndex {
    min_lat: i32,
    min_lon: i32,
    n_rows: usize,
    n_cols: usize,
    /// Occupied cells, as `row * n_cols + col`, ascending.
    cells: Flat<u64>,
    /// Pairs in `cells[i]`: `pairs[offsets[i]..offsets[i + 1]]`.
    offsets: Flat<u32>,
    pairs: Flat<u32>,
    /// Pairs added after the grid was built (edge splits), by cell (row and
    /// column on the same grid, unbounded).
    extra: HashMap<(i64, i64), Vec<u32>>,
}

/// An error unless the `cells` of an index of `n_cells` are in order and in
/// the grid, and their lists are of the `n_pairs` pairs there are.
fn check_grid(
    n_cells: u64,
    cells: &[u64],
    offsets: &[u32],
    pairs: &[u32],
    n_pairs: usize,
) -> crate::saved::io::Read<()> {
    if cells.windows(2).any(|w| w[0] >= w[1]) || cells.last().is_some_and(|&c| c >= n_cells) {
        return Err("street index: cells out of order or out of the grid".to_string());
    }
    if offsets.first().is_some_and(|&first| first != 0)
        || offsets.windows(2).any(|w| w[0] > w[1])
        || offsets.last().map_or(0, |&end| end as usize) != pairs.len()
    {
        return Err("street index: offsets out of order".to_string());
    }
    crate::saved::io::all_below(pairs, n_pairs, "street index")
}

/// Cell side in fixed-point degrees (0.005 degrees, about 550 m).
const CELL: i64 = 50_000;

/// Margin around a query envelope when looking up split pairs. A pair can
/// be within the link radius of a point and still lie a few fixed-point
/// units outside the query envelope, whose longitude half-width is
/// truncated to an integer and whose distances are measured after
/// truncating the scaled longitude difference (the overshoot is below
/// `2 + 1 / cos(lat)` units; one cell covers it up to 89.998 degrees).
/// The margin keeps every split pair a query could select.
const EXTRA_MARGIN: i64 = CELL;

/// The box of two boxes, `(min_lat, min_lon, max_lat, max_lon)`.
fn joined(a: (i32, i32, i32, i32), b: (i32, i32, i32, i32)) -> (i32, i32, i32, i32) {
    (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3))
}

/// Bounding box `(min_lat, min_lon, max_lat, max_lon)` of pair `k`.
pub fn pair_bbox(net: &StreetNetwork, k: usize) -> (i32, i32, i32, i32) {
    let mut b = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
    for (lat, lon) in net.pair_points(k) {
        b = (b.0.min(lat), b.1.min(lon), b.2.max(lat), b.3.max(lon));
    }
    b
}

/// Half a turn, fixed-point.
const HALF_TURN: f64 = 180.0 * FIXED_FACTOR;

/// Whether pair `k`, whose box is `(_, min_lon, _, max_lon)`, is drawn from
/// one side of the 180th meridian to the other. By its coordinates it goes
/// round the world the other way, along places it is nowhere near.
fn crosses_the_180th(
    net: &StreetNetwork,
    k: usize,
    (_, lon0, _, lon1): (i32, i32, i32, i32),
) -> bool {
    from_to(lon0, lon1) > HALF_TURN && {
        let before = net.pair_points(k);
        let mut steps = before.zip(net.pair_points(k).skip(1));
        steps.any(|(a, b)| from_to(a.1, b.1).abs() > HALF_TURN)
    }
}

impl EdgeIndex {
    /// The index of all the pairs of `net` but the ferries and those drawn
    /// across the 180th meridian, made over up to `n_threads` threads.
    /// (Nothing is linked to a ferry, and those of a few segments across the
    /// sea would be in most of the cells; nor to a street across the
    /// meridian, of which OpenStreetMap has none: its ways end there.)
    pub fn build(net: &StreetNetwork, n_threads: usize) -> Self {
        let n_pairs = net.pair_from.len();
        if n_pairs == 0 {
            return EdgeIndex::default();
        }
        let blocks: Vec<std::ops::Range<usize>> = (0..n_pairs)
            .step_by(1 << 14)
            .map(|k| k..(k + (1 << 14)).min(n_pairs))
            .collect();
        let indexed =
            |&k: &usize| !net.is_ferry(2 * k) && !crosses_the_180th(net, k, pair_bbox(net, k));
        let mut all = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
        par::in_order(
            &blocks,
            n_threads,
            |pairs| {
                let boxes = pairs.clone().filter(indexed).map(|k| pair_bbox(net, k));
                boxes.fold((i32::MAX, i32::MAX, i32::MIN, i32::MIN), joined)
            },
            |b| all = joined(all, b),
        );
        let (min_lat, min_lon, max_lat, max_lon) = all;
        if min_lat > max_lat {
            return EdgeIndex::default();
        }
        let n_rows = ((i64::from(max_lat) - i64::from(min_lat)) / CELL + 1) as usize;
        let n_cols = ((i64::from(max_lon) - i64::from(min_lon)) / CELL + 1) as usize;
        let cells_of = |k: usize| {
            let b = pair_bbox(net, k);
            let r0 = (i64::from(b.0) - i64::from(min_lat)) / CELL;
            let r1 = (i64::from(b.2) - i64::from(min_lat)) / CELL;
            let c0 = (i64::from(b.1) - i64::from(min_lon)) / CELL;
            let c1 = (i64::from(b.3) - i64::from(min_lon)) / CELL;
            (r0..=r1).flat_map(move |r| (c0..=c1).map(move |c| r * n_cols as i64 + c))
        };
        let cells = IdSet::of(&blocks, n_threads, |pairs, found| {
            let pairs = pairs.clone().filter(indexed);
            pairs.flat_map(cells_of).for_each(found);
        });
        // how many pairs each cell has, and then where the next one goes:
        // the pairs of a cell are in the order of their numbers
        let mut finder = cells.finder();
        let mut cell_at = |cell: i64| finder.index(cell).expect("a cell of the grid");
        let mut offsets = vec![0u32; cells.len() + 1];
        for cell in (0..n_pairs).filter(indexed).flat_map(cells_of) {
            offsets[cell_at(cell) + 1] += 1;
        }
        for i in 0..cells.len() {
            offsets[i + 1] += offsets[i];
        }
        let mut pairs = vec![0u32; offsets[cells.len()] as usize];
        for k in (0..n_pairs).filter(indexed) {
            for cell in cells_of(k) {
                let next = &mut offsets[cell_at(cell)];
                pairs[*next as usize] = k as u32;
                *next += 1;
            }
        }
        // each now ends where the next one starts
        offsets.copy_within(0..cells.len(), 1);
        offsets[0] = 0;
        EdgeIndex {
            min_lat,
            min_lon,
            n_rows,
            n_cols,
            cells: cells.iter().map(|cell| cell as u64).collect(),
            offsets: offsets.into(),
            pairs: pairs.into(),
            extra: HashMap::new(),
        }
    }

    /// Write the index to a section of a saved network: the grid, then
    /// the split pairs by cell in row and column order (so that the bytes
    /// do not depend on the order of the map).
    pub(crate) fn save(&self, to: &mut crate::saved::io::Sink) {
        to.i64(i64::from(self.min_lat));
        to.i64(i64::from(self.min_lon));
        to.len(self.n_rows);
        to.len(self.n_cols);
        to.vec(&self.cells);
        to.vec(&self.offsets);
        to.vec(&self.pairs);
        let mut extra: Vec<(&(i64, i64), &Vec<u32>)> = self.extra.iter().collect();
        extra.sort_unstable_by_key(|(cell, _)| **cell);
        to.column(extra.len(), extra.iter().map(|(cell, _)| cell.0));
        to.column(extra.len(), extra.iter().map(|(cell, _)| cell.1));
        to.offsets(extra.len(), extra.iter().map(|(_, pairs)| pairs.len()));
        let n = extra.iter().map(|(_, pairs)| pairs.len()).sum();
        to.column(n, extra.iter().flat_map(|(_, pairs)| pairs.iter().copied()));
    }

    /// Read the index [`EdgeIndex::save`] wrote, of a network of `n_pairs`
    /// edge pairs: an error for a grid larger than fixed-point degrees
    /// allow, cells out of order or out of the grid, or a pair that does
    /// not exist (looked at when `from` says so: [`Source::checks`](crate::saved::io::Source::checks)).
    pub(crate) fn load(
        from: &mut crate::saved::io::Source,
        n_pairs: usize,
    ) -> crate::saved::io::Read<Self> {
        use crate::saved::io::all_below;
        let fixed = |x: i64| i32::try_from(x).map_err(|_| "street index: origin out of range");
        let min_lat = fixed(from.i64()?)?;
        let min_lon = fixed(from.i64()?)?;
        // the most rows or columns a grid over 32-bit coordinates has
        let most = (1u64 << 32) / CELL as u64 + 1;
        let (n_rows, n_cols) = (from.u64()?, from.u64()?);
        if n_rows > most || n_cols > most || (n_rows == 0) != (n_cols == 0) {
            return Err(format!(
                "street index: a grid of {n_rows} by {n_cols} cells"
            ));
        }
        let cells: Flat<u64> = from.flat()?;
        // an index of nothing has no offsets at all
        let offsets: Flat<u32> = from.flat()?;
        let pairs: Flat<u32> = from.flat()?;
        let none = n_rows == 0 && cells.is_empty() && offsets.is_empty() && pairs.is_empty();
        if !none && (n_rows == 0 || offsets.len() != cells.len() + 1) {
            return Err("street index: offsets out of order".to_string());
        }
        if from.checks() {
            check_grid(n_rows * n_cols, &cells, &offsets, &pairs, n_pairs)?;
        }
        // The split pairs are few (those that park-and-rides and transit
        // stops cut) and are put in a map, so they are always looked at.
        let rows: Vec<i64> = from.vec()?;
        let cols: Vec<i64> = from.vec_of(rows.len(), "street index split cells")?;
        let keys: Vec<(i64, i64)> = rows.into_iter().zip(cols).collect();
        if keys.windows(2).any(|w| w[0] >= w[1]) {
            return Err("street index: split cells out of order".to_string());
        }
        let off = from.offsets(keys.len(), "street index split pairs")?;
        let split: Vec<u32> = from.vec_of(off.total(), "street index split pairs")?;
        all_below(&split, n_pairs, "street index")?;
        let extra = keys
            .into_iter()
            .enumerate()
            .map(|(i, cell)| (cell, split[off.range(i)].to_vec()))
            .collect();
        Ok(EdgeIndex {
            min_lat,
            min_lon,
            n_rows: n_rows as usize,
            n_cols: n_cols as usize,
            cells,
            offsets,
            pairs,
            extra,
        })
    }

    /// Which of its arrays are used where a saved network is.
    #[cfg(test)]
    pub(crate) fn in_place(&self) -> Vec<(&'static str, bool)> {
        vec![
            ("cells", self.cells.is_in_place()),
            ("offsets", self.offsets.is_in_place()),
            ("pairs", self.pairs.is_in_place()),
        ]
    }

    /// Grid row and column of a fixed-point position (unbounded).
    fn cell_of(&self, lat: i64, lon: i64) -> (i64, i64) {
        (
            (lat - i64::from(self.min_lat)).div_euclid(CELL),
            (lon - i64::from(self.min_lon)).div_euclid(CELL),
        )
    }

    /// Register a pair created after the grid was built, with its bounding
    /// box. The pair's geometry must stay inside that box (later splits of
    /// the pair cut it at points on its geometry, so it does).
    pub fn insert_extra(&mut self, pair: u32, bbox: (i32, i32, i32, i32)) {
        let (r0, c0) = self.cell_of(i64::from(bbox.0), i64::from(bbox.1));
        let (r1, c1) = self.cell_of(i64::from(bbox.2), i64::from(bbox.3));
        for r in r0..=r1 {
            for c in c0..=c1 {
                self.extra.entry((r, c)).or_default().push(pair);
            }
        }
    }

    /// Pairs whose cells overlap an envelope, fixed-point, in no particular
    /// order and with repeats: every pair whose bounding box meets the
    /// envelope, and possibly others. Split pairs are looked up with
    /// [`EXTRA_MARGIN`] around the envelope.
    pub fn query(
        &self,
        min_lat: i64,
        min_lon: i64,
        max_lat: i64,
        max_lon: i64,
        out: &mut Vec<u32>,
    ) {
        out.clear();
        if !self.extra.is_empty() {
            let (r0, c0) = self.cell_of(min_lat - EXTRA_MARGIN, min_lon - EXTRA_MARGIN);
            let (r1, c1) = self.cell_of(max_lat + EXTRA_MARGIN, max_lon + EXTRA_MARGIN);
            let n_cells = (r1 - r0 + 1).saturating_mul(c1 - c0 + 1);
            if n_cells > self.extra.len() as i64 {
                for (&(r, c), pairs) in &self.extra {
                    if (r0..=r1).contains(&r) && (c0..=c1).contains(&c) {
                        out.extend_from_slice(pairs);
                    }
                }
            } else {
                for r in r0..=r1 {
                    for c in c0..=c1 {
                        if let Some(pairs) = self.extra.get(&(r, c)) {
                            out.extend_from_slice(pairs);
                        }
                    }
                }
            }
        }
        if self.n_rows == 0 {
            return;
        }
        let clamp_row = |lat: i64| {
            ((lat - i64::from(self.min_lat)).div_euclid(CELL)).clamp(0, self.n_rows as i64 - 1)
                as usize
        };
        let clamp_col = |lon: i64| {
            ((lon - i64::from(self.min_lon)).div_euclid(CELL)).clamp(0, self.n_cols as i64 - 1)
                as usize
        };
        if max_lat < i64::from(self.min_lat) || max_lon < i64::from(self.min_lon) {
            return;
        }
        let max_lat_grid = i64::from(self.min_lat) + self.n_rows as i64 * CELL;
        let max_lon_grid = i64::from(self.min_lon) + self.n_cols as i64 * CELL;
        if min_lat >= max_lat_grid || min_lon >= max_lon_grid {
            return;
        }
        let (c0, c1) = (clamp_col(min_lon) as u64, clamp_col(max_lon) as u64);
        for r in clamp_row(min_lat)..=clamp_row(max_lat) {
            let row = r as u64 * self.n_cols as u64;
            let mut i = self.cells.partition_point(|&cell| cell < row + c0);
            while i < self.cells.len() && self.cells[i] <= row + c1 {
                out.extend_from_slice(
                    &self.pairs[self.offsets[i] as usize..self.offsets[i + 1] as usize],
                );
                i += 1;
            }
        }
    }
}

/// Edge flag a mode needs to link (R5 `allowsStreetMode`).
pub fn link_flag(mode: super::Mode) -> u32 {
    match mode {
        super::Mode::Walk => ALLOWS_PEDESTRIAN,
        super::Mode::Bicycle => ALLOWS_BIKE,
        super::Mode::Car => ALLOWS_CAR,
    }
}

/// The directions in which a mode must be allowed on a street for a point to
/// link to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Open {
    /// Both, as R5 has it: whoever starts there may go either way, and the
    /// matrices, isochrones and itineraries need not ask which.
    BothWays,
    /// One at least: the ends of the driving directions
    /// ([`find_split_driving`]).
    OneWay,
}

/// Link a point to the nearest eligible edge, first within 300 m then within
/// 1600 m (R5 `StreetLayer.findSplit`). `scratch` is a reusable buffer.
pub fn find_split(
    net: &StreetNetwork,
    lat: f64,
    lon: f64,
    mode: super::Mode,
    scratch: &mut Vec<u32>,
) -> Option<Split> {
    find_split_open(net, lat, lon, mode, Open::BothWays, scratch)
}

/// [`find_split`] for a car that is told the way: the nearest edge that cars
/// may use in one direction at least, by the same radii and the same rule
/// between equals. Of a one-way street only the open direction may be left
/// along and arrived by: [`Router::set_origin_heading`](super::p2p::Router::set_origin_heading)
/// is told it ([`heading`](super::bearing::heading)), and the searches see
/// to the destination.
pub(crate) fn find_split_driving(
    net: &StreetNetwork,
    lat: f64,
    lon: f64,
    scratch: &mut Vec<u32>,
) -> Option<Split> {
    find_split_open(net, lat, lon, super::Mode::Car, Open::OneWay, scratch)
}

fn find_split_open(
    net: &StreetNetwork,
    lat: f64,
    lon: f64,
    mode: super::Mode,
    open: Open,
    scratch: &mut Vec<u32>,
) -> Option<Split> {
    [INITIAL_LINK_RADIUS_M, LINK_RADIUS_M]
        .into_iter()
        .find_map(|radius| find_split_within(net, lat, lon, radius, (mode, open), scratch))
}

/// Whether a car may go along the street of a split one way only.
pub(crate) fn is_one_way(net: &StreetNetwork, split: &Split) -> bool {
    let open = |e: u32| net.edge_flags[e as usize] & ALLOWS_CAR != 0;
    open(split.edge) != open(split.edge + 1)
}

/// The junctions, at the ends of its street, that a split of a one-way
/// street is at: the car that gets there need not go onto the street, which
/// may take a turn back or be forbidden. Of streets with two ways it is not
/// asked, for the trip to be that of the itineraries.
///
/// A street that ends where it starts has one junction, at which the split is
/// once, where it is along the line: there the car is without going round it
/// ([`is_round`]).
pub(crate) fn at_ends(net: &StreetNetwork, split: &Split) -> super::p2p::AtEnds {
    let one_way = is_one_way(net, split);
    let is_at = |v: u32| one_way && is_at(net, split, v);
    if split.vertex0 == split.vertex1 && is_at(split.vertex0) {
        let first = split.distance0_mm <= split.distance1_mm;
        return [first, !first];
    }
    [is_at(split.vertex0), is_at(split.vertex1)]
}

/// Whether a split is where vertex `v` is.
fn is_at(net: &StreetNetwork, split: &Split, v: u32) -> bool {
    let v = v as usize;
    (net.v_lat[v], net.v_lon[v]) == (split.fixed_lat, split.fixed_lon)
}

/// The junctions that a split is at: the ends of its street that are there,
/// each once.
fn junctions(net: &StreetNetwork, split: &Split) -> Vec<u32> {
    let mut ends = vec![split.vertex0, split.vertex1];
    ends.dedup();
    ends.retain(|&v| is_at(net, split, v));
    ends
}

/// Whether two splits are at the same junction, be it on other streets.
pub(crate) fn at_one_junction(net: &StreetNetwork, a: &Split, b: &Split) -> bool {
    let of_b = junctions(net, b);
    junctions(net, a).iter().any(|v| of_b.contains(v))
}

/// The ways out of the junction that a split is at, for a car that stands
/// there: every directed edge that a car may enter at it, with the place as
/// a split of the street of that edge. None for a split at no junction.
pub(crate) fn ways_out_of_junction(net: &StreetNetwork, split: &Split) -> Vec<(Split, u32)> {
    let out = junctions(net, split).into_iter();
    let out = out.flat_map(|v| net.out_edges(v as usize).iter().copied());
    let by_car = |e: &u32| net.edge_flags[*e as usize] & (ALLOWS_CAR | LINK) == ALLOWS_CAR;
    let at_start_of = |e: u32| {
        let k = e as usize / 2;
        let length = net.pair_length_mm[k];
        let (distance0_mm, seg) = match e % 2 {
            0 => (0, 0),
            _ => (length, net.pair_points(k).count() as u32 - 2),
        };
        Split {
            edge: e & !1,
            vertex0: net.pair_from[k],
            vertex1: net.pair_to[k],
            distance0_mm,
            distance1_mm: length - distance0_mm,
            seg,
            ..*split
        }
    };
    out.filter(by_car).map(|e| (at_start_of(e), e)).collect()
}

/// Whether going onto the directed edge `onto` of the street of a place that
/// is at the ends `there` of it is going round a street that ends where it
/// starts, back to where the car already is.
pub(crate) fn is_round(net: &StreetNetwork, there: super::p2p::AtEnds, onto: u32) -> bool {
    let onto = onto as usize;
    !there[onto % 2] && there[1 - onto % 2] && net.edge_from(onto) == net.edge_to(onto)
}

/// Points linked per batch by [`link_points`].
const LINK_BATCH: usize = 512;

/// [`find_split`] for `n` points, `point(i)` giving point `i` as `(lat,
/// lon)`, shared out in batches among up to `n_threads` threads (0 = all
/// cores): the splits in point order, the same whatever the number of
/// threads. `None` when `cancel` is cancelled, which the workers check
/// between batches.
pub(crate) fn link_points(
    net: &StreetNetwork,
    n: usize,
    point: impl Fn(usize) -> (f64, f64) + Sync,
    mode: super::Mode,
    n_threads: usize,
    cancel: &crate::CancelToken,
) -> Option<Vec<Option<Split>>> {
    let mut out = vec![None; n];
    let n_threads = super::router::worker_threads(n_threads, n.div_ceil(LINK_BATCH));
    let batches = std::sync::Mutex::new(out.chunks_mut(LINK_BATCH).enumerate());
    crate::sys::scoped(0..n_threads, |_| {
        let mut scratch = Vec::new();
        while !cancel.is_cancelled() {
            // nothing panics while the lock is held
            let next = batches.lock().unwrap_or_else(|e| e.into_inner()).next();
            let Some((b, slots)) = next else { break };
            for (k, slot) in slots.iter_mut().enumerate() {
                let (lat, lon) = point(b * LINK_BATCH + k);
                *slot = find_split(net, lat, lon, mode, &mut scratch);
            }
        }
    });
    (!cancel.is_cancelled()).then_some(out)
}

/// R5 `Split.find` within one radius.
pub fn find_split_radius(
    net: &StreetNetwork,
    lat: f64,
    lon: f64,
    radius_m: f64,
    mode: super::Mode,
    scratch: &mut Vec<u32>,
) -> Option<Split> {
    find_split_within(net, lat, lon, radius_m, (mode, Open::BothWays), scratch)
}

fn find_split_within(
    net: &StreetNetwork,
    lat: f64,
    lon: f64,
    radius_m: f64,
    by: (super::Mode, Open),
    scratch: &mut Vec<u32>,
) -> Option<Split> {
    candidates_within(net, lat, lon, radius_m, scratch);
    select_split(net, lat, lon, radius_m, by, scratch)
}

/// The pairs that may be within the radius of a point, and others, in order.
fn candidates_within(
    net: &StreetNetwork,
    lat: f64,
    lon: f64,
    radius_m: f64,
    scratch: &mut Vec<u32>,
) {
    let fixed_lat = java_int(lat * FIXED_FACTOR);
    let fixed_lon = java_int(lon * FIXED_FACTOR);
    let cos_lat = lat.to_radians().cos();
    let radius_lat = i64::from(java_int(radius_m / METERS_PER_DEGREE_LAT * FIXED_FACTOR));
    let radius_lon = i64::from(java_int(radius_lat as f64 / cos_lat));
    net.index.query(
        i64::from(fixed_lat) - radius_lat,
        i64::from(fixed_lon) - radius_lon,
        i64::from(fixed_lat) + radius_lat,
        i64::from(fixed_lon) + radius_lon,
        scratch,
    );
    scratch.sort_unstable();
    scratch.dedup();
}

/// The nearest eligible pair among `candidates` within the radius, ties to
/// the lowest pair. The result does not depend on the order of the
/// candidates, nor on extra candidates beyond the radius.
fn select_split(
    net: &StreetNetwork,
    lat: f64,
    lon: f64,
    radius_m: f64,
    (mode, open): (super::Mode, Open),
    candidates: &[u32],
) -> Option<Split> {
    let from = Around::new(lat, lon, radius_m);
    let flag = link_flag(mode) | LINKABLE;
    let allowed = |e: usize| net.edge_flags[e] & flag == flag;
    let eligible = |k: usize| match open {
        Open::BothWays => allowed(2 * k) && allowed(2 * k + 1),
        Open::OneWay => allowed(2 * k) || allowed(2 * k + 1),
    };
    let near = candidates.iter().map(|&k| k as usize);
    let near = near
        .filter(|&k| eligible(k))
        .filter_map(|k| from.near(net, k));
    let best = near.min_by_key(|n| (n.square, n.pair))?;
    Some(from.split(net, &best))
}

/// The units from `a` to `b`, which an `i32` may not have room for: a
/// segment may go from one end of the longitudes to the other.
#[inline]
fn from_to(a: i32, b: i32) -> f64 {
    f64::from(b) - f64::from(a)
}

/// A point to be linked, and the radius around it.
struct Around {
    fixed_lat: i32,
    fixed_lon: i32,
    cos_lat: f64,
    /// Fixed-point units of latitude, squared.
    sq_radius: i64,
}

/// The place of a pair nearest to a point.
#[derive(Clone, Copy)]
struct Near {
    /// Fixed-point units of latitude, squared.
    square: i64,
    pair: usize,
    /// Segment of the pair's line, how far along it from 0 to 1, and where.
    seg: usize,
    part: f64,
    place: (i32, i32),
}

impl Near {
    /// Metres from the point.
    fn metres(&self) -> f64 {
        (self.square as f64).sqrt() / FIXED_FACTOR * METERS_PER_DEGREE_LAT
    }
}

impl Around {
    fn new(lat: f64, lon: f64, radius_m: f64) -> Around {
        let radius_lat = i64::from(java_int(radius_m / METERS_PER_DEGREE_LAT * FIXED_FACTOR));
        Around {
            fixed_lat: java_int(lat * FIXED_FACTOR),
            fixed_lon: java_int(lon * FIXED_FACTOR),
            cos_lat: lat.to_radians().cos(),
            sq_radius: radius_lat * radius_lat,
        }
    }

    /// The place of pair `k` nearest to the point, the first of equals along
    /// its line; `None` when it is not within the radius.
    fn near(&self, net: &StreetNetwork, k: usize) -> Option<Near> {
        let Around {
            fixed_lat,
            fixed_lon,
            cos_lat,
            ..
        } = *self;
        let mut best: Option<Near> = None;
        let mut prev: Option<(i32, i32)> = None;
        for (seg_plus_one, (plat, plon)) in net.pair_points(k).enumerate() {
            let Some((lat0, lon0)) = prev.replace((plat, plon)) else {
                continue;
            };
            let (lat1, lon1) = (plat, plon);
            let part = segment_fraction(lon0, lat0, lon1, lat1, fixed_lon, fixed_lat, cos_lat);
            let p_lon = java_int(f64::from(lon0) + part * from_to(lon0, lon1));
            let p_lat = java_int(f64::from(lat0) + part * from_to(lat0, lat1));
            let dx = (f64::from(p_lon.wrapping_sub(fixed_lon)) * cos_lat) as i64;
            let dy = i64::from(p_lat) - i64::from(fixed_lat);
            let square = dx * dx + dy * dy;
            if square < self.sq_radius && best.map_or(true, |b| square < b.square) {
                best = Some(Near {
                    square,
                    pair: k,
                    seg: seg_plus_one - 1,
                    part,
                    place: (p_lat, p_lon),
                });
            }
        }
        best
    }

    fn split(&self, net: &StreetNetwork, near: &Near) -> Split {
        let k = near.pair;
        // Length along the edge up to the split, planar at the point's latitude.
        let mut before = 0.0f64;
        let mut prev: Option<(i32, i32)> = None;
        for (seg_plus_one, (plat, plon)) in net.pair_points(k).enumerate() {
            let Some((lat0, lon0)) = prev.replace((plat, plon)) else {
                continue;
            };
            let seg = seg_plus_one - 1;
            if seg <= near.seg {
                let dx = from_to(lon0, plon) * self.cos_lat;
                let dy = from_to(lat0, plat);
                let mut len = (dx * dx + dy * dy).sqrt();
                if seg == near.seg {
                    len *= near.part;
                }
                before += len;
            }
        }
        let length_mm = net.pair_length_mm[k];
        let before_deg = f64::from(java_int(before)) / FIXED_FACTOR;
        let d0 = java_int(before_deg * METERS_PER_DEGREE_LAT * 1000.0).clamp(0, length_mm);
        let to_edge_deg = (near.square as f64).sqrt() / FIXED_FACTOR;
        Split {
            edge: (2 * k) as u32,
            vertex0: net.pair_from[k],
            vertex1: net.pair_to[k],
            distance0_mm: d0,
            distance1_mm: length_mm - d0,
            distance_to_edge_mm: java_int(to_edge_deg * METERS_PER_DEGREE_LAT * 1000.0),
            seg: near.seg as u32,
            fixed_lat: near.place.0,
            fixed_lon: near.place.1,
        }
    }
}

/// Where a car that moves with this bearing is likely to be: as
/// [`find_split_driving`], but that
///
/// - the streets a car does not stop on ([`LINKABLE`] is missing: motorways,
///   tunnels, covered ways) count too, where a direction open to cars agrees
///   with the bearing;
/// - of the streets a little farther than the nearest, up to
///   [`FARTHER`] times the accuracy of the point and [`FARTHEST_M`] metres,
///   those that agree come before the nearest, if that does not. Among them,
///   the difference of the bearings counts as metres: 90 degrees as many as
///   the farthest of them may be farther. Ties go to the nearest, then to
///   the lowest pair.
///
/// When none agrees it is the nearest that a car may stop on. Of a street
/// open both ways the direction that agrees better is looked at.
pub(crate) fn find_split_moving(
    net: &StreetNetwork,
    lat: f64,
    lon: f64,
    bearing: &Bearing,
    scratch: &mut Vec<u32>,
) -> Option<Split> {
    let away = |n: &Near| bearing.away_from_street(net, n.pair, n.seg, n.place);
    let farther = (FARTHER * bearing.accuracy).min(FARTHEST_M);
    [INITIAL_LINK_RADIUS_M, LINK_RADIUS_M]
        .into_iter()
        .find_map(|radius| {
            candidates_within(net, lat, lon, radius, scratch);
            let point = Around::new(lat, lon, radius);
            let near = |&k: &u32| {
                let k = k as usize;
                // connectors to stops and car parks are no streets
                let street = |e: usize| net.edge_flags[e] & (ALLOWS_CAR | LINK) == ALLOWS_CAR;
                if (!street(2 * k) && !street(2 * k + 1)) || net.is_ferry(2 * k) {
                    return None;
                }
                let near = point.near(net, k)?;
                let stops = net.edge_flags[2 * k] & LINKABLE != 0;
                (stops || away(&near).is_some()).then_some(near)
            };
            // looked at twice rather than kept: there may be hundreds
            let nearest = scratch.iter().filter_map(near);
            let nearest = nearest.min_by_key(|n| (n.square, n.pair))?;
            let most = nearest.metres() + farther;
            let agreeing = scratch.iter().filter_map(near);
            let agreeing = agreeing.filter(|n| n.metres() <= most);
            let agreeing =
                agreeing.filter_map(|n| Some((n.metres() + farther * away(&n)? / 90.0, n)));
            let best = agreeing.min_by(|(a, m), (b, n)| {
                let nearer = (m.square, m.pair).cmp(&(n.square, n.pair));
                a.total_cmp(b).then(nearer)
            });
            Some(point.split(net, &best.map_or(nearest, |b| b.1)))
        })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::osm::pbf::{Extract, Tags, Way};
    use crate::street::build::network_from_extract;
    use crate::street::parkride::get_or_create_vertex_near;
    use crate::street::restrictions::Cuts;
    use crate::street::Mode;

    /// Deterministic pseudo-random numbers for the tests (xorshift).
    pub(crate) struct Rng(pub u64);
    impl Rng {
        pub fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }
        /// Uniform in [0, 1).
        pub fn unit(&mut self) -> f64 {
            (self.next() >> 11) as f64 / (1u64 << 53) as f64
        }
    }

    /// An `n` x `n` grid of residential streets from (`lat0`, `lon0`), `step`
    /// degrees between intersections, with two shape points on every block
    /// side; every position is jittered so edges cross cell boundaries at
    /// arbitrary places.
    pub(crate) fn jittered_grid(
        rng: &mut Rng,
        n: usize,
        lat0: f64,
        lon0: f64,
        step: f64,
    ) -> Extract {
        let fixed = |d: f64| (d * 1e7).round() as i32;
        let jitter = |rng: &mut Rng| (rng.unit() - 0.5) * step * 0.3;
        let mut pos = vec![(0.0, 0.0); n * n];
        for r in 0..n {
            for c in 0..n {
                pos[r * n + c] = (
                    lat0 + r as f64 * step + jitter(rng),
                    lon0 + c as f64 * step + jitter(rng),
                );
            }
        }
        let mut ex = Extract::default();
        for (i, &(lat, lon)) in pos.iter().enumerate() {
            ex.node_ids.push(1 + i as i64);
            ex.lat.push(fixed(lat));
            ex.lon.push(fixed(lon));
            ex.ref_counts.push(2);
        }
        let mut next_id = 1 + (n * n) as i64;
        let tags = || Tags(vec![("highway".into(), "residential".into())]);
        for vertical in [false, true] {
            for line in 0..n {
                let at = |i: usize| if vertical { i * n + line } else { line * n + i };
                let mut nodes = Vec::new();
                for i in 0..n {
                    nodes.push(1 + at(i) as i64);
                    if i + 1 == n {
                        break;
                    }
                    let (a, b) = (pos[at(i)], pos[at(i + 1)]);
                    for t in [1.0 / 3.0, 2.0 / 3.0] {
                        ex.node_ids.push(next_id);
                        ex.lat
                            .push(fixed(a.0 + t * (b.0 - a.0) + jitter(rng) * 0.3));
                        ex.lon
                            .push(fixed(a.1 + t * (b.1 - a.1) + jitter(rng) * 0.3));
                        ex.ref_counts.push(1);
                        nodes.push(next_id);
                        next_id += 1;
                    }
                }
                ex.ways.push(Way {
                    id: 1 + (usize::from(vertical) * n + line) as i64,
                    tags: tags(),
                    nodes,
                });
            }
        }
        ex
    }

    /// The index returns a subset of the pairs, so selection over it must
    /// give what selection over every pair gives, including after many edge
    /// splits (the split pairs are indexed by cell), for points inside and
    /// outside the network and both link radii.
    #[test]
    fn indexed_candidates_select_like_all_pairs() {
        let mut rng = Rng(0x2545_f491_4f6c_dd1d);
        let (n, lat0, lon0, step) = (20, -23.6, -46.7, 0.004);
        let mut net = network_from_extract(jittered_grid(&mut rng, n, lat0, lon0, step));
        let span = step * (n - 1) as f64;
        let point = |rng: &mut Rng| {
            (
                lat0 - 0.02 + rng.unit() * (span + 0.04),
                lon0 - 0.02 + rng.unit() * (span + 0.04),
            )
        };
        let mut scratch = Vec::new();
        let mut checked = 0;
        for i in 0..1500 {
            let (lat, lon) = point(&mut rng);
            get_or_create_vertex_near(&mut net, &mut Cuts::default(), lat, lon, Mode::Walk);
            if i % 50 != 0 {
                continue;
            }
            let all: Vec<u32> = (0..net.pair_from.len() as u32).collect();
            for _ in 0..50 {
                let (lat, lon) = point(&mut rng);
                for mode in [Mode::Walk, Mode::Car] {
                    for radius in [INITIAL_LINK_RADIUS_M, LINK_RADIUS_M] {
                        let indexed = find_split_radius(&net, lat, lon, radius, mode, &mut scratch);
                        let every =
                            select_split(&net, lat, lon, radius, (mode, Open::BothWays), &all);
                        assert_eq!(indexed, every, "({lat}, {lon}) radius {radius}");
                        checked += usize::from(every.is_some());
                    }
                }
            }
        }
        assert!(checked > 3_000, "{checked}");
        assert!(net.pair_from.len() > 1_500, "{}", net.pair_from.len());
    }

    /// Each cell a pair's box meets has it, by the order of the cells and
    /// then of the pairs, with any number of threads.
    #[test]
    fn the_index_has_every_pair_in_the_cells_of_its_box() {
        let mut rng = Rng(11);
        let net = network_from_extract(jittered_grid(&mut rng, 30, -8.1, -34.9, 0.004));
        let boxes: Vec<_> = (0..net.pair_from.len())
            .map(|k| pair_bbox(&net, k))
            .collect();
        let lat0 = boxes.iter().map(|b| b.0).min().unwrap();
        let lon0 = boxes.iter().map(|b| b.1).min().unwrap();
        let cell = |x: i32, from: i32| (i64::from(x) - i64::from(from)) / CELL;
        let mut cells: std::collections::BTreeMap<(i64, i64), Vec<u32>> = Default::default();
        for (k, b) in (0..).zip(&boxes) {
            for r in cell(b.0, lat0)..=cell(b.2, lat0) {
                for c in cell(b.1, lon0)..=cell(b.3, lon0) {
                    cells.entry((r, c)).or_default().push(k);
                }
            }
        }
        assert!(cells.len() > 100);
        for n_threads in [1, 4] {
            let index = EdgeIndex::build(&net, n_threads);
            assert_eq!((index.min_lat, index.min_lon), (lat0, lon0));
            let number = |&(r, c): &(i64, i64)| (r as usize * index.n_cols + c as usize) as u64;
            assert!(index.cells.iter().copied().eq(cells.keys().map(number)));
            for (w, pairs) in index.offsets.windows(2).zip(cells.values()) {
                assert_eq!(&index.pairs[w[0] as usize..w[1] as usize], &pairs[..]);
            }
        }
    }

    /// The places on a segment longer than an `i32` has room for are where
    /// its coordinates say (nothing finds such a one by the index, which a
    /// file may say otherwise).
    #[test]
    fn a_segment_may_be_longer_than_an_i32_has_room_for() {
        let mut ex = jittered_grid(&mut Rng(5), 10, -16.8, 179.0, 0.002);
        ex.node_ids.push(5_000);
        ex.lat.push(ex.lat[0]);
        ex.lon.push(-1_790_000_000);
        ex.ref_counts.push(1);
        ex.ways.push(Way {
            id: 5_000,
            tags: Tags(vec![("highway".into(), "residential".into())]),
            nodes: vec![1, 5_000],
        });
        let net = network_from_extract(ex);
        let all: Vec<u32> = (0..net.pair_from.len() as u32).collect();
        let lat = f64::from(net.v_lat[net.pair_from[net.pair_from.len() - 1] as usize]) / 1e7;
        for lon in [-178.0, -90.0, 0.0, 100.0, 178.0] {
            let by = (Mode::Car, Open::BothWays);
            let split = select_split(&net, lat + 1e-4, lon, LINK_RADIUS_M, by, &all);
            let split = split.expect("the long street");
            assert_eq!(net.pair_way[split.edge as usize / 2], 5_000);
            let off = f64::from(split.fixed_lon) - lon * 1e7;
            assert!(off.abs() < 10.0, "{split:?} for {lon}");
        }
    }

    /// Two small networks 60 degrees apart: the index holds the occupied
    /// cells only, and queries in either area select as over every pair.
    #[test]
    fn far_apart_areas_index_only_occupied_cells() {
        let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
        let mut ex = jittered_grid(&mut rng, 8, -30.0, -51.0, 0.002);
        let mut far = jittered_grid(&mut rng, 8, 30.0, 9.0, 0.002);
        const SHIFT: i64 = 1_000_000;
        for id in &mut far.node_ids {
            *id += SHIFT;
        }
        for w in &mut far.ways {
            w.id += SHIFT;
            for n in &mut w.nodes {
                *n += SHIFT;
            }
        }
        ex.node_ids.append(&mut far.node_ids);
        ex.lat.append(&mut far.lat);
        ex.lon.append(&mut far.lon);
        ex.ref_counts.append(&mut far.ref_counts);
        ex.ways.append(&mut far.ways);
        let net = network_from_extract(ex);
        // A dense grid would have about 12,000 x 12,000 cells.
        assert!(net.index.cells.len() < 100, "{}", net.index.cells.len());
        let all: Vec<u32> = (0..net.pair_from.len() as u32).collect();
        let mut scratch = Vec::new();
        for (lat0, lon0) in [(-30.0, -51.0), (30.0, 9.0)] {
            for _ in 0..500 {
                let lat = lat0 - 0.01 + rng.unit() * 0.035;
                let lon = lon0 - 0.01 + rng.unit() * 0.035;
                for radius in [INITIAL_LINK_RADIUS_M, LINK_RADIUS_M] {
                    assert_eq!(
                        find_split_radius(&net, lat, lon, radius, Mode::Walk, &mut scratch),
                        select_split(&net, lat, lon, radius, (Mode::Walk, Open::BothWays), &all)
                    );
                }
            }
        }
    }
}
