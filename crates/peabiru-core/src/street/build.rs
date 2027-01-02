//! Building a [`StreetNetwork`] from an OpenStreetMap PBF extract, following
//! R5 7.6 `StreetLayer.loadFromOsm`.

use super::flags::*;
use super::geom::{
    first_last_angles, haversine_m, node_fixed, radians_to_brads, vertex_fixed, FIXED_FACTOR,
};
use super::labels::{
    car_speed_ms, is_way_routable, label_lts, linkable, lts_of, permissions, speed_to_cms, tag,
};
use super::names::NamesBuilder;
use super::restrictions::{MembersPresent, RestrictionWays};
use super::surface::{self, SurfaceSpeeds, UntaggedStreets, WayNote};
use super::vertex_flags::*;
use super::{link, StreetNetwork};
use crate::flat::Flat;
use crate::osm::ids::{Finder, Flags, IdSet, Ranks};
use crate::osm::par;
use crate::osm::pbf::{read_packed, read_threads, Packed, PbfError, PbfSource, ReadOptions};
#[cfg(test)]
use crate::osm::pbf::{Extract, Way};
use crate::osm::ways::Chunk;
use crate::NetworkError;

/// Smallest strongly connected component kept per mode (R5 `MIN_SUBGRAPH_SIZE`).
pub const MIN_SUBGRAPH_SIZE: usize = 40;

/// Options for [`build_network`](crate::build_network) and [`build_from_dir`](crate::build_from_dir).
/// Fill it in by changing the fields of [`BuildOptions::default()`].
#[derive(Debug, Clone, Default)]
#[non_exhaustive]
pub struct BuildOptions {
    /// Worker threads for reading the PBF; 0 (the default) means all cores,
    /// and more than the cores available are not used.
    pub n_threads: usize,
    /// Build the transit layer even from GTFS feeds with errors of
    /// priority `HIGH`. By default (`false`) each feed is first checked as
    /// [`gtfs_errors`](crate::gtfs_errors) checks it, and
    /// the build fails when any feed has an error
    /// of priority `HIGH`, or is one gtfs-lib fails to load at all (see
    /// [`NetworkError::high_priority_gtfs_errors`](crate::NetworkError::high_priority_gtfs_errors)).
    /// With `true` the feeds are not checked: peabiru builds what it can
    /// read, leaving out trips that refer to stops or routes that do not
    /// exist, and [`TransitLayer::feed_warnings`](crate::TransitLayer::feed_warnings)
    /// says which feeds would have been refused, and why.
    pub ignore_gtfs_errors: bool,
    /// The slope cost function for walking and cycling, applied from an
    /// elevation raster: [`build_from_dir`](crate::build_from_dir) reads the
    /// directory's `.tif` file, and
    /// [`build_from_bytes_with_elevation`](crate::build_from_bytes_with_elevation)
    /// takes its bytes. [`Elevation::None`](crate::Elevation::None) (the
    /// default) ignores any raster; so does a build with no raster, and so
    /// does [`build_network`](crate::build_network), which reads a `.pbf` file only.
    pub elevation: crate::Elevation,
    /// Keep the names of the streets with the network (`false` by
    /// default), for [`driving_directions`](crate::driving_directions), which
    /// needs them, and for
    /// [`street_edge_attributes`](crate::street_edge_attributes) to give: of
    /// each OpenStreetMap way, its `name`, `ref`,
    /// `destination`, `destination:ref`, `junction:ref` and `highway`
    /// tags. They change no result of any other function; they take some
    /// 5 to 15 bytes per street segment, in memory and in the saved
    /// network ([`Network::save`](crate::Network::save)).
    pub street_names: bool,
    /// Build the hierarchy of the car trips and keep it with the network
    /// (`false` by default). [`driving_directions`](crate::driving_directions)
    /// and the direct car trips of
    /// [`detailed_itineraries`](crate::detailed_itineraries) and
    /// [`trip_options`](crate::trip_options) then take a few
    /// milliseconds at most whatever the distance, from the first call on, where
    /// they otherwise search a part of the network that grows with the
    /// trip, after some preparation in every process that is long on the
    /// network of a large country. They take the same seconds either way;
    /// among ways of equal time, another one may be given. No other
    /// function uses it or changes.
    ///
    /// It takes time and memory when the network is built, and space in the
    /// saved network ([`Network::save`](crate::Network::save)): for the
    /// streets of a city, a second and tens of megabytes; for those of a
    /// large country, minutes and gigabytes. A scenario that
    /// changes the car speeds, and a network derived from this one with new
    /// stops, are searched without it.
    pub car_hierarchy: bool,
    /// Keep only what a car needs (`false` by default): the street segments
    /// open to cars, their names and the turn restrictions on them. The
    /// network, in memory and saved, is then smaller, and
    /// [`driving_directions`](crate::driving_directions),
    /// [`match_trace`](crate::match_trace) and the other functions give for
    /// [`Mode::Car`](crate::Mode::Car) what they give on the whole network:
    /// a point is linked to the nearest street that a car may use in both,
    /// and streets stay cut where paths met them. (Of several ways that take
    /// the same time, a trip may be given another one.) The whole network is
    /// that of the same `.pbf` file with no GTFS feed: stops cut the streets
    /// they are on and the time of each part is rounded up to a whole
    /// second, so that car trips on a network with feeds take longer: 1.5
    /// seconds on average in Helsinki, and 19, with a minute and a half at
    /// most, in Porto Alegre, where they pass more stops. The functions that route
    /// on foot, by bicycle or by public transport give an error
    /// ([`Network::is_car_only`](crate::Network::is_car_only)). Segments are
    /// numbered again, so their ids are not those of the whole network.
    ///
    /// Building with a GTFS feed is an error, and
    /// [`BuildOptions::elevation`] is not used: slopes change the times of
    /// walking and cycling alone.
    pub car_only: bool,
    /// Slow the cars down by the surface of the streets (`None`, the
    /// default, leaves their speeds as the class and the speed limit give
    /// them): the speed of each street is multiplied by the factor of its
    /// `surface` (the lowest, when the tag has several values), or of its
    /// `tracktype` where there is none, and is not above the highest speed of
    /// its `smoothness` ([`SurfaceSpeeds`]). Streets with neither tag that are
    /// taken for unpaved ([`BuildOptions::untagged_streets`]) are slowed as
    /// gravel is. Every function gives the times of these speeds, and the
    /// saved network keeps them.
    pub surface_speeds: Option<SurfaceSpeeds>,
    /// Keep of each street whether it has a toll, is a ferry or is unpaved,
    /// and take the ferries for streets that a car goes along (`false` by
    /// default). [`driving_directions`](crate::driving_directions) and the
    /// direct car trips of
    /// [`detailed_itineraries`](crate::detailed_itineraries) then say how
    /// many metres of each there are, and can keep off them
    /// ([`DrivingParams::avoid`](crate::DrivingParams::avoid)).
    ///
    /// - A toll is a way with `toll=yes`. Toll booths on a way without it
    ///   are not counted.
    /// - Ferries are the ways with `route=ferry`, for cars alone: those
    ///   whose `motorcar`, `motor_vehicle`, `vehicle` or `access` tag, the
    ///   first there is, lets cars on, and those with none of them, unless
    ///   they have only people on foot or by bicycle. A crossing takes its
    ///   `duration`, by a speed in whole centimetres per second, which
    ///   changes those of long waits by up to 5%; without that tag it is made
    ///   at 10 km/h when it is shorter than 2 km, at 20 km/h below 8 km and
    ///   at 30 km/h from there on. So is one whose `duration` is not
    ///   believed: it would be slower than 0.4 km/h, as where `10:00`, which
    ///   is ten hours, was written for ten minutes, or faster than 100 km/h;
    ///   or the file has only a part of the way. These speeds and limits are
    ///   a choice of this project. No wait is added. Points are never linked
    ///   to a ferry.
    /// - Unpaved are the streets whose `surface` (or `tracktype`, where
    ///   there is none) is compacted earth, gravel or worse, and those with
    ///   neither that are taken for unpaved
    ///   ([`BuildOptions::untagged_streets`]).
    ///
    /// Every function for cars may take the ferries, so that trips and
    /// times change where there is one, with no feature to keep off. The car
    /// hierarchy ([`BuildOptions::car_hierarchy`]) is larger by a hundredth
    /// or two. The saved network can only be read by a peabiru that knows of
    /// these features.
    pub road_features: bool,
    /// Which streets with neither `surface` nor `tracktype` are taken for
    /// unpaved, by `surface_speeds` and by `road_features`. Not used without
    /// either.
    pub untagged_streets: UntaggedStreets,
    /// Stops the making of the car hierarchy, the one long step of a build
    /// that can be stopped, from another thread: the build then fails with
    /// an error for which
    /// [`NetworkError::is_cancelled`](crate::NetworkError::is_cancelled) is
    /// true.
    pub cancel: crate::CancelToken,
}

impl BuildOptions {
    /// An error when what the options hold makes no sense.
    pub(crate) fn check(&self) -> Result<(), NetworkError> {
        let speeds = self.surface_speeds.as_ref();
        speeds
            .map_or(Ok(()), SurfaceSpeeds::check)
            .and_then(|()| self.untagged_streets.check())
            .map_err(NetworkError::options)
    }
}

/// The work of [`crate::build_network`].
pub(crate) fn build_network(
    path: impl AsRef<std::path::Path>,
    opts: &BuildOptions,
) -> Result<StreetNetwork, NetworkError> {
    let path = path.as_ref();
    let file = PbfSource::open(path).map_err(|e| in_file(path, e))?;
    build_network_from(path, file, opts)
}

fn in_file(name: &std::path::Path, error: PbfError) -> NetworkError {
    NetworkError::osm(PbfError::InFile {
        path: name.to_path_buf(),
        error: Box::new(error),
    })
}

/// [`build_network`] from the contents of a `.pbf` file; errors name the
/// file `name`.
pub(crate) fn build_network_from(
    name: &std::path::Path,
    file: PbfSource,
    opts: &BuildOptions,
) -> Result<StreetNetwork, NetworkError> {
    let not_building = |t: &[(&str, &str)]| !t.iter().any(|(k, _)| *k == "building");
    let node_tags = |t: &[(&str, &str)]| {
        t.iter()
            .any(|(k, _)| matches!(*k, "entrance" | "access" | "highway"))
    };
    let park_ride = |t: &[(&str, &str)]| {
        t.iter()
            .any(|(k, v)| *k == "park_ride" && super::parkride::is_park_and_ride_value(v))
    };
    // Routable ways become edges; park-and-ride ways (routable or not) are
    // linked to the streets afterwards.
    let ways = |t: &[(&str, &str)]| {
        is_way_routable(t) || park_ride(t) || (opts.road_features && surface::is_ferry(t))
    };
    let read = ReadOptions {
        way_filter: &ways,
        relation_filter: Some(&super::restrictions::is_restriction),
        node_tag_filter: Some(&node_tags),
        ref_count_filter: Some(&not_building),
        poi_filter: Some(&park_ride),
        n_threads: opts.n_threads,
    };
    let extract = read_packed(&file, &read).map_err(|e| in_file(name, e))?;
    drop(file);
    let net = network_from_packed(extract, opts).map_err(|e| in_file(name, e))?;
    with_streets(net, opts).map_err(|e| in_file(name, e))
}

/// The network as `opts` ask for it, which is an error without a street, or
/// without one for cars when it is for them alone.
fn with_streets(net: StreetNetwork, opts: &BuildOptions) -> Result<StreetNetwork, PbfError> {
    if !has_street(&net, |_| true) {
        return Err(PbfError::NoStreets);
    }
    if !opts.car_only {
        return Ok(net);
    }
    let net = super::car_only::keep_what_a_car_needs(net, read_threads(opts.n_threads, usize::MAX));
    match has_street(&net, |flags| flags & ALLOWS_CAR != 0) {
        true => Ok(net),
        false => Err(PbfError::NoStreets),
    }
}

/// Whether the network has a street whose flags, those of its two directions
/// together, are `such`. Connectors (park-and-ride links) are the only pairs
/// that do not come from a way, and every mode may use them, and splits only
/// exist where a street pair does. Ferries alone are no streets either.
fn has_street(net: &StreetNetwork, such: impl Fn(u32) -> bool) -> bool {
    let mut pairs = net.edge_flags.chunks_exact(2).zip(0..);
    pairs.any(|(f, k)| (f[0] | f[1]) & LINK == 0 && !net.is_ferry(2 * k) && such(f[0] | f[1]))
}

/// In place of the number of a node that the file does not have.
const ABSENT: u32 = u32::MAX;

/// The nodes of the ways, as the workers look them up.
struct Nodes {
    ids: IdSet,
    /// In 1e-7 degrees, `i32::MIN` when the file does not have the node.
    lat: Vec<i32>,
    lon: Vec<i32>,
    /// Two ways meet there, or one meets itself.
    intersection: Flags,
    impassable: Flags,
    signal: Flags,
}

impl Nodes {
    /// The number of a node, when the file has it.
    #[inline]
    fn find(&self, finder: &mut Finder, id: i64) -> Option<usize> {
        finder.index(id).filter(|&i| self.lat[i] != i32::MIN)
    }

    /// R5 fixed coordinates of a node that the file has.
    #[inline]
    fn fixed(&self, i: usize) -> (i32, i32) {
        (node_fixed(self.lat[i]), node_fixed(self.lon[i]))
    }

    /// The length of a way, of the steps whose two `nodes` the file has, and
    /// whether it has them all.
    fn metres(&self, nodes: &[u32]) -> (f64, bool) {
        let deg = |fixed: i32| f64::from(fixed) / FIXED_FACTOR;
        let place = |i: u32| {
            let (lat, lon) = self.fixed(i as usize);
            (deg(lat), deg(lon))
        };
        let steps = nodes.windows(2).filter(|w| !w.contains(&ABSENT));
        let metres = steps.map(|w| {
            let (a, b) = (place(w[0]), place(w[1]));
            haversine_m(a.0, a.1, b.0, b.1)
        });
        (metres.sum(), !nodes.contains(&ABSENT))
    }

    /// Call `segment(begin, end)` for the parts a way is cut into, by the
    /// places of their ends among its `nodes`, which are [`ABSENT`] when the
    /// file does not have them: the first of a segment may be, no other.
    fn segments(&self, nodes: &[u32], mut segment: impl FnMut(usize, usize)) {
        let mut begin = 0usize;
        for (n, &i) in nodes.iter().enumerate().skip(1) {
            if i == ABSENT {
                break; // R5 bails out of a way with an undefined node
            }
            let i = i as usize;
            let last = n == nodes.len() - 1;
            if self.intersection.get(i) || last || self.impassable.get(i) {
                segment(begin, n);
                begin = n;
            }
        }
    }
}

/// What a way gives each of its edge pairs.
struct WayEdges {
    way: i64,
    /// Forward and backward.
    flags: [u32; 2],
    speed_cms: [i16; 2],
    class: u8,
    /// What it says of its surface, toll and ferry, when that is asked for.
    note: WayNote,
}

impl WayEdges {
    /// Those of a way of `metres`, be they all of it or not (asked for when
    /// it is a ferry).
    fn of(
        id: i64,
        tags: &[(&str, &str)],
        how: &BuildOptions,
        metres: impl Fn() -> (f64, bool),
    ) -> Self {
        let ferry = how.road_features && surface::is_ferry(tags);
        let note = match how.road_features || how.surface_speeds.is_some() {
            true => WayNote::of(tags, &how.untagged_streets, ferry),
            false => WayNote::default(),
        };
        let mut edges = match ferry && !is_way_routable(tags) {
            false => Self::of_street(id, tags),
            true => WayEdges {
                way: id,
                flags: [ALLOWS_CAR; 2],
                speed_cms: [1; 2],
                class: 4,
                note,
            },
        };
        edges.note = note;
        if ferry {
            // (that of a street too: one may walk onto it, not link to it)
            let (metres, whole) = metres();
            let (open, speed) = surface::ferry_of(tags, metres, whole);
            for (flags, open) in edges.flags.iter_mut().zip(open) {
                *flags &= !LINKABLE;
                if !open {
                    *flags &= !ALLOWS_CAR;
                }
            }
            edges.speed_cms = [speed; 2];
        }
        edges
    }

    fn of_street(id: i64, tags: &[(&str, &str)]) -> Self {
        let speed = |back| speed_to_cms(car_speed_ms(tags, back));
        let (mut fwd, mut bwd) = permissions(tags);
        if (fwd | bwd) & ALL_PERMISSIONS != 0 {
            label_lts(tags, &mut fwd, &mut bwd);
            if linkable(tags) {
                fwd |= LINKABLE;
                bwd |= LINKABLE;
            }
            // TypeOfEdgeLabeler
            if tag(tags, "junction") == Some("roundabout") {
                fwd |= ROUNDABOUT;
                bwd |= ROUNDABOUT;
            }
        }
        WayEdges {
            way: id,
            flags: [fwd, bwd],
            speed_cms: [speed(false), speed(true)],
            // R5 StreetClass.forWay
            class: match tag(tags, "highway") {
                Some("motorway") => 0,
                Some("primary") => 1,
                Some("secondary") => 2,
                Some("tertiary") => 3,
                _ => 4,
            },
            note: WayNote::default(),
        }
    }

    /// Whether its segments become edges at all.
    fn any(&self) -> bool {
        (self.flags[0] | self.flags[1]) & ALL_PERMISSIONS != 0
    }
}

/// A part of a way between two of its nodes that become vertices.
struct Segment {
    /// The nodes; the first is [`ABSENT`] when the file does not have it.
    ends: [u32; 2],
    /// The edge pair, unless there is none; the vertices are made anyway.
    pair: Option<Pair>,
}

struct Pair {
    length_mm: i32,
    /// Points between the ends.
    n_geom: u32,
    in_brad: i8,
    out_brad: i8,
}

/// What the ways of a chunk become, but for the numbers of the vertices,
/// which follow the order of all the ways.
#[derive(Default)]
struct Cut {
    /// The routable ways: their place in the chunk, and how many segments
    /// they have.
    ways: Vec<(usize, WayEdges, usize)>,
    segments: Vec<Segment>,
    /// The points of the pairs between their ends, end to end.
    geom: Vec<[i32; 2]>,
    envelope: Option<(i32, i32, i32, i32)>,
    /// What the pairs take in the index of the streets ([`cells_of`]).
    cells: u64,
    /// The outlines of the park-and-ride ways.
    areas: Vec<Vec<(i32, i32)>>,
}

impl Cut {
    fn of(chunk: &Chunk, nodes: &Nodes, how: &BuildOptions) -> Cut {
        let mut cut = Cut::default();
        let mut finder = nodes.ids.finder();
        let (mut tags, mut at) = (Vec::new(), Vec::new());
        for (i, way) in chunk.iter().enumerate() {
            way.tags(&mut tags);
            at.clear();
            at.extend(way.nodes().map(|id| {
                let found = nodes.find(&mut finder, id);
                found.map_or(ABSENT, |i| i as u32)
            }));
            if tag(&tags, "park_ride").is_some_and(super::parkride::is_park_and_ride_value) {
                // R5 cannot handle a park-and-ride way with a missing node; skip it
                if !at.contains(&ABSENT) {
                    let outline = at.iter().map(|&i| nodes.fixed(i as usize));
                    cut.areas.push(outline.collect());
                }
            }
            let street = is_way_routable(&tags);
            if street || (how.road_features && surface::is_ferry(&tags)) {
                let edges = WayEdges::of(way.id, &tags, how, || nodes.metres(&at));
                let before = cut.segments.len();
                let (envelope, cells) = (cut.envelope, cut.cells);
                nodes.segments(&at, |begin, end| {
                    let segment = cut.segment(nodes, &at[begin..=end], edges.any());
                    cut.segments.push(segment);
                });
                if edges.note.is_ferry() {
                    cut.cells = cells; // none is in the index
                }
                if !street {
                    // the box is that of the streets, which grids are made
                    // over, and not of the sea
                    cut.envelope = envelope;
                }
                let n = cut.segments.len() - before;
                cut.ways.push((i, edges, n));
            }
        }
        cut
    }

    /// The segment over the nodes `at`, with a pair when a mode may use it.
    fn segment(&mut self, nodes: &Nodes, at: &[u32], used: bool) -> Segment {
        let ends = [at[0], at[at.len() - 1]];
        let none = Segment { ends, pair: None };
        if at[0] == ABSENT {
            return none;
        }
        // R5 grows the street layer's envelope with every node of the
        // segment before any check can drop the segment.
        let start = self.geom.len();
        let points = at.iter().map(|&i| nodes.fixed(i as usize));
        self.geom.extend(points.map(|(lat, lon)| [lat, lon]));
        let mut bounds = None;
        for &[lat, lon] in &self.geom[start..] {
            bounds = grown(bounds, (lat, lat, lon, lon));
        }
        if let Some(bounds) = bounds {
            self.envelope = grown(self.envelope, bounds);
        }
        let deg = |fixed: i32| f64::from(fixed) / FIXED_FACTOR;
        let mut length_m = 0.0;
        for w in self.geom[start..].windows(2) {
            length_m += haversine_m(deg(w[0][0]), deg(w[0][1]), deg(w[1][0]), deg(w[1][1]));
        }
        // (written for a length that is not a number to be none that fits)
        let fits = length_m * 1000.0 <= f64::from(i32::MAX);
        if !fits || !used {
            self.geom.truncate(start);
            return none;
        }
        self.cells += bounds.map_or(0, |b| cells_of(b, &self.geom[start..]));
        // Angles use the vertex coordinates at the ends and the node
        // coordinates in between (R5 getGeometry), as (lon, lat) degrees.
        let last = self.geom.len() - 1;
        for i in [start, last] {
            self.geom[i] = self.geom[i].map(vertex_fixed);
        }
        let points = self.geom[start..].iter();
        let points: Vec<(f64, f64)> = points.map(|&[lat, lon]| (deg(lon), deg(lat))).collect();
        let (first_angle, last_angle) = first_last_angles(&points);
        // the ends are not kept
        self.geom.truncate(last);
        self.geom.remove(start);
        Segment {
            ends,
            pair: Some(Pair {
                length_mm: (length_m * 1000.0) as i32,
                n_geom: (self.geom.len() - start) as u32,
                in_brad: radians_to_brads(first_angle),
                out_brad: radians_to_brads(last_angle),
            }),
        }
    }
}

/// The side of the cells of the index of the streets (`street::link`), which
/// has every street in all the cells of its box.
const CELL: i64 = 50_000;

/// About how many cells of the index the street over `points` is in, whose
/// box is `(min_lat, max_lat, min_lon, max_lon)`: none when it is drawn
/// across the 180th meridian.
fn cells_of((lat0, lat1, lon0, lon1): (i32, i32, i32, i32), points: &[[i32; 2]]) -> u64 {
    const HALF_TURN: i64 = 180 * FIXED_FACTOR as i64;
    let to = |a: i32, b: i32| i64::from(b) - i64::from(a);
    let far = |w: &[[i32; 2]]| to(w[0][1], w[1][1]).abs() > HALF_TURN;
    if to(lon0, lon1) > HALF_TURN && points.windows(2).any(far) {
        return 0;
    }
    ((to(lat0, lat1) / CELL + 1) * (to(lon0, lon1) / CELL + 1)) as u64
}

/// The bound on the cells of all the streets, one in each of its cells: for
/// any file, and for each pair of edges. A street across 1,500 km, which is
/// as long as one may be, has eight million; on average, those of Helsinki are
/// in 1.0, those of Chile and Brazil in 1.5.
const CELLS: (u64, u64) = (1 << 24, 64);

/// Most pairs of edges and points between their ends that a network can have,
/// with room for those that park-and-rides and stops add, so that their
/// numbers fit where they are kept.
const MOST_PAIRS: usize = 1_000_000_000;
const MOST_POINTS: usize = 3_000_000_000;

/// The box of two boxes, `(min_lat, max_lat, min_lon, max_lon)`.
fn grown(a: Option<(i32, i32, i32, i32)>, b: (i32, i32, i32, i32)) -> Option<(i32, i32, i32, i32)> {
    let a = a.unwrap_or(b);
    Some((a.0.min(b.0), a.1.max(b.1), a.2.min(b.2), a.3.max(b.3)))
}

/// The vertices of the network being built.
struct Vertices {
    /// The nodes that may become vertices.
    ends: Ranks,
    /// Vertex currently mapped to each of them, or `u32::MAX`.
    of: Vec<u32>,
}

impl Vertices {
    /// R5 `getVertexIndexForOsmNode`: one vertex per node, except that an
    /// impassable node gets a fresh vertex at every reference.
    fn vertex(&mut self, net: &mut StreetNetwork, nodes: &Nodes, i: u32) -> u32 {
        let i = i as usize;
        let of = &mut self.of[self.ends.of(i)];
        if *of != u32::MAX && !nodes.impassable.get(i) {
            return *of;
        }
        *of = net.v_lat.len() as u32;
        let (lat, lon) = nodes.fixed(i);
        net.v_lat.push(vertex_fixed(lat));
        net.v_lon.push(vertex_fixed(lon));
        let mut f = 0;
        if nodes.signal.get(i) {
            f |= TRAFFIC_SIGNAL;
        }
        if nodes.impassable.get(i) {
            f |= IMPASSABLE;
        }
        net.v_flags.push(f);
        *of
    }
}

/// Build the network from what was read of a file with [`build_network`]'s
/// options (routable ways, reference counts over non-building ways, node
/// tags), over up to `how.n_threads` threads, whose number changes nothing.
/// Of the other options, those of the streets' names and features count. An
/// error when the streets are such that it would take time or memory with no
/// proportion to them.
fn network_from_packed(ex: Packed, how: &BuildOptions) -> Result<StreetNetwork, PbfError> {
    let n_threads = how.n_threads;
    let n = ex.node_ids.len();
    assert!(n < ABSENT as usize, "streets of more than 2^32 nodes");
    let n_threads = read_threads(n_threads, usize::MAX);
    let (mut impassable, mut signal) = (Flags::new(n), Flags::new(n));
    let mut tags = Vec::new();
    let mut finder = ex.node_ids.finder();
    for node in ex.node_tags.iter().flat_map(Chunk::iter) {
        if let Some(i) = finder.index(node.id) {
            node.tags(&mut tags);
            signal.set(i, tag(&tags, "highway") == Some("traffic_signals"));
            impassable.set(i, is_impassable(&tags));
        }
    }
    let [_, intersection] = ex.referenced.unwrap_or_default();
    let nodes = Nodes {
        ids: ex.node_ids,
        lat: ex.lat,
        lon: ex.lon,
        intersection,
        impassable,
        signal,
    };
    let rules = RestrictionWays::of(&ex.relations, &ex.ways);

    // How much there is to come, so that no array is larger than it has to
    // be, nor copied to grow; and which nodes may become vertices.
    let ends = Flags::new(n);
    let (mut n_pairs, mut n_geom) = (0, 0);
    par::in_order(
        &ex.ways.chunks,
        n_threads,
        |chunk| {
            let mut finder = nodes.ids.finder();
            let (mut n_pairs, mut n_geom) = (0, 0);
            let mut at = Vec::new();
            for way in chunk.iter() {
                at.clear();
                at.extend(way.nodes().map(|id| {
                    let found = nodes.find(&mut finder, id);
                    found.map_or(ABSENT, |i| i as u32)
                }));
                nodes.segments(&at, |begin, end| {
                    n_pairs += 1;
                    n_geom += end - begin - 1;
                    for i in [at[begin], at[end]].into_iter().filter(|&i| i != ABSENT) {
                        ends.raise(i as usize);
                    }
                });
            }
            (n_pairs, n_geom)
        },
        |more| (n_pairs, n_geom) = (n_pairs + more.0, n_geom + more.1),
    );
    if n_pairs > MOST_PAIRS || n_geom > MOST_POINTS {
        return Err(PbfError::Format(format!(
            "its streets have {n_pairs} segments and {n_geom} points between their ends: a \
             network can have {MOST_PAIRS} and {MOST_POINTS}"
        )));
    }
    let mut cells = 0;
    let ends = ends.ranks();
    let mut net = StreetNetwork::default();
    net.reserve(ends.len(), n_pairs, n_geom);
    let mut vertices = Vertices {
        of: vec![u32::MAX; ends.len()],
        ends,
    };

    let mut names = how.street_names.then(NamesBuilder::default);
    let asked = how.road_features || how.surface_speeds.is_some();
    let mut notes = asked.then(Vec::new);
    let mut areas: Vec<Vec<(i32, i32)>> = Vec::new();
    let mut chunks = ex.ways.chunks.into_iter();
    loop {
        // (the ways are let go of as they are done with)
        let some: Vec<Chunk> = chunks.by_ref().take(16 * n_threads).collect();
        if some.is_empty() {
            break;
        }
        let mut done = some.iter();
        par::in_order(
            &some,
            n_threads,
            |chunk| Cut::of(chunk, &nodes, how),
            |cut| {
                let chunk = done.next().expect("a result per chunk");
                areas.extend(cut.areas);
                cells += cut.cells;
                if let Some(more) = cut.envelope {
                    net.envelope = grown(net.envelope, more);
                }
                let mut at = net.geom.len() as u32;
                net.geom.extend_from_slice(&cut.geom);
                let mut segments = cut.segments.into_iter();
                for (i, edges, n) in cut.ways {
                    let record = names.as_mut().map(|names| {
                        let mut tags = Vec::new();
                        chunk.way(i).tags(&mut tags);
                        let may = match edges.note.is_ferry() {
                            true => (edges.flags[0], edges.flags[1]),
                            false => permissions(&tags),
                        };
                        names.record(&tags, may)
                    });
                    for Segment { ends, pair } in segments.by_ref().take(n) {
                        // Vertices are created first, even if there is no pair.
                        let ends = ends.map(|i| match i {
                            ABSENT => ABSENT,
                            i => vertices.vertex(&mut net, &nodes, i),
                        });
                        let Some(pair) = pair else { continue };
                        net.push_way_pair(&edges, ends, &pair, at);
                        at += pair.n_geom;
                        if let Some((names, record)) = names.as_mut().zip(record) {
                            names.push(record);
                        }
                        if let Some(notes) = &mut notes {
                            notes.push(edges.note);
                        }
                    }
                }
            },
        );
    }
    if cells > CELLS.0 + CELLS.1 * n_pairs as u64 {
        let what =
            "its streets are far longer than streets are: there is no index of so many places";
        return Err(PbfError::Format(what.to_string()));
    }
    // before anything splits a pair or adds a connector
    net.names = names.map(NamesBuilder::finish);
    let vertex_of = {
        let mut finder = nodes.ids.finder();
        rules.vertices(|id| {
            let i = finder.index(id)?;
            // (a node that is on no segment is not one of the ends)
            let there = vertices.ends.has(i);
            let v = there.then(|| vertices.of[vertices.ends.of(i)])?;
            (v != u32::MAX).then_some(v)
        })
    };
    drop((nodes, vertices));

    build_adjacency(&mut net);
    apply_intersection_lts(&mut net);
    for (mode_flag, walk_counts) in [
        (ALLOWS_CAR, false),
        (ALLOWS_PEDESTRIAN, false),
        (ALLOWS_BIKE, true),
    ] {
        prune_islands(&mut net, mode_flag, walk_counts);
    }
    if let Some(notes) = notes {
        let speeds = how.surface_speeds.as_ref();
        let features = surface::apply(&mut net, &notes, speeds, &how.untagged_streets);
        net.features = how.road_features.then_some(features);
    }
    net.index = link::EdgeIndex::build(&net, n_threads);

    // The turn restrictions, with the streets whole; then what the cuts of
    // the park-and-rides make of them. (R5 makes them after the cuts, with
    // the lists of edges from before.)
    let members = MembersPresent {
        nodes: &ex.member_nodes_present,
        ways: &ex.member_ways_present,
    };
    let vertex_for_node = |id: i64| vertex_of.get(&id).copied();
    super::restrictions::apply_turn_restrictions(
        &mut net,
        &ex.relations,
        &members,
        &rules,
        &vertex_for_node,
    )?;

    // Park-and-ride: areas (ways, in id order) then nodes (in id order).
    let pr_nodes: Vec<(f64, f64)> = ex
        .pois
        .iter()
        .map(|&(_, lat, lon)| {
            (
                f64::from(node_fixed(lat)) / FIXED_FACTOR,
                f64::from(node_fixed(lon)) / FIXED_FACTOR,
            )
        })
        .collect();
    let cuts = super::parkride::apply_park_and_ride(&mut net, &areas, &pr_nodes)?;
    build_adjacency(&mut net);
    cuts.mend(&mut net);
    Ok(net)
}

/// The network of an extract made by hand (see its conversion to
/// [`Packed`]).
#[cfg(test)]
pub(crate) fn network_from_extract_with(ex: Extract, street_names: bool) -> StreetNetwork {
    let how = BuildOptions {
        street_names,
        ..BuildOptions::default()
    };
    network_from_extract_as(ex, &how)
}

/// [`network_from_extract_with`] the options of `how` that say what is made
/// of the ways.
#[cfg(test)]
pub(crate) fn network_from_extract_as(ex: Extract, how: &BuildOptions) -> StreetNetwork {
    let over = |ex: Extract, n_threads| {
        let how = BuildOptions {
            n_threads,
            ..how.clone()
        };
        network_from_packed(ex.into(), &how).unwrap()
    };
    let (one, many) = (over(ex.clone(), 1), over(ex, 3));
    let bytes = |net: &StreetNetwork| {
        let mut to = crate::saved::io::Sink::default();
        super::saved::save_arrays(net, &mut to);
        super::saved::save_index(net, &mut to);
        super::saved::save_rules(net, &mut to);
        super::saved::save_adjacency(net, &mut to);
        to.into_bytes()
    };
    assert!(
        bytes(&one) == bytes(&many),
        "the threads change the network"
    );
    assert_eq!(one.names, many.names);
    assert_eq!(one.features, many.features);
    many
}

/// [`network_from_extract_with`] without street names.
#[cfg(test)]
pub(crate) fn network_from_extract(ex: Extract) -> StreetNetwork {
    network_from_extract_with(ex, false)
}

/// R5 `isImpassable` (step-free routing off).
fn is_impassable(t: &[(&str, &str)]) -> bool {
    if t.is_empty() {
        return false;
    }
    if tag(t, "entrance") == Some("emergency") {
        return true;
    }
    if tag(t, "access") == Some("no") {
        let null_or_no = |k: &str| matches!(tag(t, k), None | Some("no"));
        return null_or_no("foot") && null_or_no("bicycle");
    }
    false
}

impl StreetNetwork {
    /// Room for so many vertices, edge pairs and points of their geometry,
    /// and for a few more, which connectors and splits may add.
    fn reserve(&mut self, n_vertices: usize, n_pairs: usize, n_geom: usize) {
        fn room<T: crate::flat::Plain>(array: &mut Flat<T>, n: usize) {
            array.own().reserve_exact(n + n / 64 + 64);
        }
        room(&mut self.v_lat, n_vertices);
        room(&mut self.v_lon, n_vertices);
        room(&mut self.v_flags, n_vertices);
        room(&mut self.pair_from, n_pairs);
        room(&mut self.pair_to, n_pairs);
        room(&mut self.pair_length_mm, n_pairs);
        room(&mut self.pair_way, n_pairs);
        room(&mut self.pair_class, n_pairs);
        room(&mut self.pair_geom, n_pairs);
        room(&mut self.geom, n_geom);
        room(&mut self.pair_in_brad, n_pairs);
        room(&mut self.pair_out_brad, n_pairs);
        room(&mut self.edge_flags, 2 * n_pairs);
        room(&mut self.edge_speed_cms, 2 * n_pairs);
    }

    /// Add the pair of a segment of a way between the vertices `ends`, whose
    /// geometry starts at `geom`.
    fn push_way_pair(&mut self, way: &WayEdges, ends: [u32; 2], pair: &Pair, geom: u32) {
        self.pair_from.push(ends[0]);
        self.pair_to.push(ends[1]);
        self.pair_length_mm.push(pair.length_mm);
        self.pair_way.push(way.way);
        self.pair_class.push(way.class);
        self.pair_geom.push([geom, geom + pair.n_geom]);
        self.pair_in_brad.push(pair.in_brad);
        self.pair_out_brad.push(pair.out_brad);
        self.edge_flags.extend_from_slice(&way.flags);
        self.edge_speed_cms.extend_from_slice(&way.speed_cms);
    }
}

/// The edges leaving and entering each vertex, each list in the order of the
/// edges.
pub(crate) fn build_adjacency(net: &mut StreetNetwork) {
    // (the lists there are go before the new ones are made)
    net.out_offsets = Flat::default();
    net.out_edges = Flat::default();
    net.in_offsets = Flat::default();
    net.in_edges = Flat::default();
    let nv = net.n_vertices();
    let ne = net.n_edges();
    let lists = |vertex: &dyn Fn(usize) -> usize| {
        // where the list of each vertex goes on
        let mut next = vec![0u32; nv + 1];
        for e in 0..ne {
            next[vertex(e) + 1] += 1;
        }
        for v in 0..nv {
            next[v + 1] += next[v];
        }
        let mut edges = vec![0u32; ne];
        for e in 0..ne {
            let v = vertex(e);
            edges[next[v] as usize] = e as u32;
            next[v] += 1;
        }
        // each now ends where the next one starts
        next.copy_within(0..nv, 1);
        next[0] = 0;
        (next.into(), edges.into())
    };
    let (out_offsets, out_edges) = lists(&|e| net.edge_from(e));
    let (in_offsets, in_edges) = lists(&|e| net.edge_to(e));
    net.out_offsets = out_offsets;
    net.out_edges = out_edges;
    net.in_offsets = in_offsets;
    net.in_edges = in_edges;
}

/// Spread the highest LTS at each unsignalled vertex to every edge touching
/// it (R5 `applyIntersectionCosts`).
fn apply_intersection_lts(net: &mut StreetNetwork) {
    let nv = net.n_vertices();
    let mut stress = vec![0i32; nv]; // 0 = signalled, skipped
    for (v, s) in stress.iter_mut().enumerate() {
        if net.v_flags[v] & TRAFFIC_SIGNAL != 0 {
            continue;
        }
        let mut max_lts = 1;
        for &e in net.in_edges(v).iter().chain(net.out_edges(v)) {
            let f = net.edge_flags[e as usize];
            if f & BIKE_LTS_2 != 0 {
                max_lts = max_lts.max(2);
            }
            if f & BIKE_LTS_3 != 0 {
                max_lts = max_lts.max(3);
            }
            if f & BIKE_LTS_4 != 0 {
                max_lts = max_lts.max(4);
            }
        }
        *s = max_lts;
    }
    for (v, &s) in stress.iter().enumerate() {
        if s == 0 {
            continue;
        }
        let incident: Vec<u32> = net
            .in_edges(v)
            .iter()
            .chain(net.out_edges(v))
            .copied()
            .collect();
        for e in incident {
            let f = &mut net.edge_flags[e as usize];
            if *f & BIKE_LTS_EXPLICIT != 0 {
                continue;
            }
            let own = lts_of(*f & (BIKE_LTS_2 | BIKE_LTS_3 | BIKE_LTS_4));
            let lts = s.max(own);
            *f &= !LTS_MASK;
            *f |= match lts {
                1 => BIKE_LTS_1,
                2 => BIKE_LTS_2,
                3 => BIKE_LTS_3,
                _ => BIKE_LTS_4,
            };
        }
    }
}

/// Remove `mode_flag` around every vertex in a strongly connected component
/// smaller than [`MIN_SUBGRAPH_SIZE`] (R5 `TarjanIslandPruner`). For bikes the
/// component graph also follows walkable edges (`walk_counts`).
fn prune_islands(net: &mut StreetNetwork, mode_flag: u32, walk_counts: bool) {
    let usable = |e: usize| {
        let f = net.edge_flags[e];
        f & mode_flag != 0 || (walk_counts && f & ALLOWS_PEDESTRIAN != 0)
    };
    let comp = strongly_connected_components(net, &usable);
    let mut size = vec![0usize; comp.iter().copied().max().map_or(0, |m| m as usize + 1)];
    for &c in &comp {
        size[c as usize] += 1;
    }
    for v in 0..net.n_vertices() {
        if size[comp[v] as usize] < MIN_SUBGRAPH_SIZE {
            let incident: Vec<u32> = net
                .out_edges(v)
                .iter()
                .chain(net.in_edges(v))
                .copied()
                .collect();
            for e in incident {
                net.edge_flags[e as usize] &= !mode_flag;
            }
        }
    }
}

/// Iterative Tarjan: component id of every vertex over the edges `usable`
/// accepts.
pub(super) fn strongly_connected_components(
    net: &StreetNetwork,
    usable: &dyn Fn(usize) -> bool,
) -> Vec<u32> {
    const UNVISITED: u32 = u32::MAX;
    let nv = net.n_vertices();
    let mut index = vec![UNVISITED; nv];
    let mut low = vec![0u32; nv];
    let mut on_stack = vec![false; nv];
    let mut comp = vec![UNVISITED; nv];
    let mut stack: Vec<u32> = Vec::new();
    let mut next_index = 0u32;
    let mut next_comp = 0u32;
    // call stack of (vertex, position in its out-edge list)
    let mut calls: Vec<(u32, u32)> = Vec::new();
    for root in 0..nv {
        if index[root] != UNVISITED {
            continue;
        }
        calls.push((root as u32, 0));
        index[root] = next_index;
        low[root] = next_index;
        next_index += 1;
        stack.push(root as u32);
        on_stack[root] = true;
        while let Some(&(v, pos0)) = calls.last() {
            let v = v as usize;
            let edges = net.out_edges(v);
            let mut pos = pos0 as usize;
            let mut child = None;
            while pos < edges.len() {
                let e = edges[pos] as usize;
                pos += 1;
                if !usable(e) {
                    continue;
                }
                let w = net.edge_to(e);
                if index[w] == UNVISITED {
                    child = Some(w);
                    break;
                } else if on_stack[w] {
                    low[v] = low[v].min(index[w]);
                }
            }
            calls.last_mut().expect("call stack").1 = pos as u32;
            if let Some(w) = child {
                index[w] = next_index;
                low[w] = next_index;
                next_index += 1;
                stack.push(w as u32);
                on_stack[w] = true;
                calls.push((w as u32, 0));
                continue;
            }
            calls.pop();
            if let Some(&(p, _)) = calls.last() {
                let p = p as usize;
                low[p] = low[p].min(low[v]);
            }
            if low[v] == index[v] {
                loop {
                    let w = stack.pop().expect("Tarjan stack underflow") as usize;
                    on_stack[w] = false;
                    comp[w] = next_comp;
                    if w == v {
                        break;
                    }
                }
                next_comp += 1;
            }
        }
    }
    comp
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::street::link::tests::{jittered_grid, Rng};

    /// A network for cars alone is an error when no street is open to them,
    /// although the connectors of a park-and-ride are.
    #[test]
    fn a_park_and_ride_is_no_street_for_cars() {
        use crate::osm::pbf::Tags;
        let build = |highway: &str, park_ride: bool, car_only: bool| {
            let mut ex = jittered_grid(&mut Rng(7), 8, -23.5, -46.6, 0.003);
            for way in &mut ex.ways {
                way.tags = Tags(vec![("highway".into(), highway.into())]);
            }
            if park_ride {
                ex.pois.push((9_999, -234_925_000, -465_925_000));
            }
            let how = BuildOptions {
                car_only,
                ..BuildOptions::default()
            };
            with_streets(network_from_extract(ex), &how)
        };
        let walks = build("footway", true, false).unwrap();
        let open = walks.edge_flags.iter().filter(|f| **f & ALLOWS_CAR != 0);
        assert!(open.count() >= 2 && walks.n_edges() > 100);
        for park_ride in [false, true] {
            let none = build("footway", park_ride, true);
            assert!(matches!(none, Err(PbfError::NoStreets)), "{park_ride}");
            assert!(build("residential", park_ride, true).unwrap().n_edges() > 100);
        }
    }

    /// An extract read without reference counts builds, with the counts of
    /// its own ways; on a network where every shared node is shared by kept
    /// ways that is the same network.
    #[test]
    fn extract_without_ref_counts_gets_them_from_its_ways() {
        let ex = jittered_grid(&mut Rng(7), 6, -23.5, -46.6, 0.003);
        let mut bare = ex.clone();
        bare.ref_counts.clear();
        let (a, b) = (network_from_extract(ex), network_from_extract(bare));
        assert!(a.pair_from.len() > 50);
        assert_eq!(a.pair_from, b.pair_from);
        assert_eq!(a.pair_to, b.pair_to);
        assert_eq!(a.pair_length_mm, b.pair_length_mm);
        assert_eq!(a.geom, b.geom);
    }

    /// Extracts built by hand do not make the public builder panic: nodes
    /// without coordinates count as absent from the file, and other
    /// inconsistencies give some network rather than a crash.
    #[test]
    fn inconsistent_extracts_do_not_panic() {
        use crate::osm::pbf::{Member, MemberKind, Relation, Tags};
        let ex = jittered_grid(&mut Rng(3), 5, -23.5, -46.6, 0.003);
        let n = ex.node_ids.len();
        let full = network_from_extract(ex.clone());

        // Coordinates of the last node missing: same as marking it absent.
        let mut short = ex.clone();
        short.lat.truncate(n - 1);
        short.lon.pop();
        short.lon.pop();
        let mut absent = ex.clone();
        for i in [n - 2, n - 1] {
            (absent.lat[i], absent.lon[i]) = (i32::MIN, i32::MIN);
        }
        let (a, b) = (network_from_extract(short), network_from_extract(absent));
        assert_eq!(a.pair_from, b.pair_from);
        assert_eq!(a.pair_length_mm, b.pair_length_mm);
        assert!(a.pair_from.len() < full.pair_from.len());

        // No coordinates at all, unsorted and repeated ids, odd ways and
        // relations.
        let mut bare = ex.clone();
        bare.lat.clear();
        bare.lon.clear();
        assert_eq!(network_from_extract(bare).n_edges(), 0);
        let mut odd = ex.clone();
        odd.node_ids.reverse();
        odd.node_ids[0] = odd.node_ids[1];
        odd.ref_counts.truncate(3);
        let highway = || Tags(vec![("highway".into(), "residential".into())]);
        odd.ways.push(Way {
            id: 1 << 40,
            tags: highway(),
            nodes: vec![],
        });
        odd.ways.push(Way {
            id: (1 << 40) + 1,
            tags: highway(),
            nodes: vec![1, 1, 1, 999_999],
        });
        odd.relations.push(Relation {
            id: 7,
            tags: Tags(vec![
                ("type".into(), "restriction".into()),
                ("restriction".into(), "no_left_turn".into()),
            ]),
            members: vec![
                Member {
                    kind: MemberKind::Way,
                    id: 1 << 40,
                    role: "from".into(),
                },
                Member {
                    kind: MemberKind::Node,
                    id: 1,
                    role: "via".into(),
                },
                Member {
                    kind: MemberKind::Way,
                    id: 424_242,
                    role: "to".into(),
                },
            ],
        });
        odd.member_ways_present = vec![1 << 40];
        odd.member_nodes_present = vec![1];
        network_from_extract(odd);
    }
}
