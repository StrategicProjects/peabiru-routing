//! Street network for walk, bike and car routing, built from OpenStreetMap
//! with the semantics of Conveyal R5 7.6, so travel times are R5's.
//!
//! The network stores edge *pairs*: pair `k` has the forward edge `2k`
//! (along the OSM way) and the backward edge `2k + 1`. Coordinates are
//! fixed-point degrees (1e-7), lengths millimetres, times whole seconds.

pub(crate) mod avoid;
pub(crate) mod bearing;
#[cfg(test)]
mod bicycle_ends_tests;
pub(crate) mod build;
pub(crate) mod car_hierarchy;
pub(crate) mod car_only;
mod ch;
#[cfg(test)]
pub(crate) mod cuts_tests;
#[cfg(test)]
mod far_tests;
pub(crate) mod features;
pub(crate) mod geom;
pub(crate) mod labels;
mod landmarks;
pub(crate) mod link;
pub(crate) mod names;
pub(crate) mod p2p;
pub(crate) mod parkride;
pub(crate) mod restrictions;
pub(crate) mod router;
pub(crate) mod saved;
pub(crate) mod scenario;
pub(crate) mod surface;

use crate::flat::Flat;
pub use bearing::Bearing;
pub use build::BuildOptions;
pub use features::RoadFeature;
use restrictions::Restrictions;
#[cfg(test)]
pub(crate) use restrictions::TurnRestriction;
pub use router::{Mode, RouteParams, StreetEngine, StreetMatrix};
pub use scenario::{CarSpeeds, LtsChange, LtsLine, Scenario, SpeedPolygon};
pub use surface::{SurfaceSpeeds, UntaggedStreets};

/// Edge flags (bit set per directed edge).
#[allow(missing_docs)]
pub mod flags {
    pub const ALLOWS_PEDESTRIAN: u32 = 1 << 0;
    pub const ALLOWS_BIKE: u32 = 1 << 1;
    pub const ALLOWS_CAR: u32 = 1 << 2;
    pub const NO_THRU_TRAFFIC_PEDESTRIAN: u32 = 1 << 3;
    pub const NO_THRU_TRAFFIC_BIKE: u32 = 1 << 4;
    pub const NO_THRU_TRAFFIC_CAR: u32 = 1 << 5;
    pub const LINKABLE: u32 = 1 << 6;
    pub const BIKE_LTS_1: u32 = 1 << 7;
    pub const BIKE_LTS_2: u32 = 1 << 8;
    pub const BIKE_LTS_3: u32 = 1 << 9;
    pub const BIKE_LTS_4: u32 = 1 << 10;
    pub const BIKE_LTS_EXPLICIT: u32 = 1 << 11;
    /// Some turn restriction starts when a car enters this edge.
    pub const RESTRICTION_START: u32 = 1 << 12;
    /// A connector (park-and-ride, later transit stops): every mode may use
    /// it, points never link to it, and two in a row are not allowed.
    pub const LINK: u32 = 1 << 13;
    /// A `junction=roundabout` way (R5's `ROUNDABOUT`; read by
    /// the `osm_link_ids` of itineraries and by the driving directions).
    pub const ROUNDABOUT: u32 = 1 << 14;

    pub const ALL_ALLOWS: u32 = ALLOWS_PEDESTRIAN | ALLOWS_BIKE | ALLOWS_CAR;
    /// Flags that make an edge worth creating (R5 `ALL_PERMISSIONS`).
    pub const ALL_PERMISSIONS: u32 =
        ALL_ALLOWS | NO_THRU_TRAFFIC_PEDESTRIAN | NO_THRU_TRAFFIC_BIKE | NO_THRU_TRAFFIC_CAR;
    pub const LTS_MASK: u32 = BIKE_LTS_1 | BIKE_LTS_2 | BIKE_LTS_3 | BIKE_LTS_4;
}

/// Vertex flags.
pub mod vertex_flags {
    pub const TRAFFIC_SIGNAL: u8 = 1 << 0;
    pub const IMPASSABLE: u8 = 1 << 1;
    /// The centre of a park-and-ride (R5 `VertexFlag.PARK_AND_RIDE`).
    pub const PARK_AND_RIDE: u8 = 1 << 2;
}

/// A routable street network for walking, cycling and driving, built by
/// [`build_network`](crate::build_network) or, with its transit stops linked to the streets, by
/// [`build_from_dir`](crate::build_from_dir).
///
/// A network is read-only once built: share it between threads by
/// reference, as every routing function takes `&StreetNetwork`. Street
/// matrices may build contraction hierarchies and keep them in the network
/// for later calls (a few megabytes for a city; see [`StreetEngine`]), and
/// travel-time surfaces keep the links of their grid's cells to the
/// streets (40 bytes a cell, at most 64 MiB in all but for the last one
/// used; see [`street_travel_time_surface`](crate::street_travel_time_surface));
/// a clone shares them.
#[derive(Debug, Clone, Default)]
pub struct StreetNetwork {
    // Invariant: the arrays below never change once a network has been
    // handed out. They are written only while building, by
    // `build::network_from_extract_with` and, in `build_from_dir`, by
    // `TransitLayer::link_stops`, both before any street matrix can have
    // run, so the hierarchies kept in `hierarchies` and the grid linkages
    // kept in `grid_links` (built from these arrays), and the hierarchy
    // of `car_hierarchy`, made after both, are never stale.
    // `link_stops` drops them all the same. Any new code that changes the
    // arrays of a network that may have been routed on must drop them too
    // (`forget_kept`).
    /// Vertex latitude, fixed-point 1e-7 degrees.
    pub(crate) v_lat: Flat<i32>,
    /// Vertex longitude, fixed-point 1e-7 degrees.
    pub(crate) v_lon: Flat<i32>,
    pub(crate) v_flags: Flat<u8>,

    /// Per pair: from and to vertex of the forward edge.
    pub(crate) pair_from: Flat<u32>,
    pub(crate) pair_to: Flat<u32>,
    /// Per pair: length in millimetres (haversine over the OSM nodes).
    pub(crate) pair_length_mm: Flat<i32>,
    /// Per pair: OSM way id.
    pub(crate) pair_way: Flat<i64>,
    /// Per pair: R5 street class code (`StreetClass.forWay`: 0 motorway,
    /// 1 primary, 2 secondary, 3 tertiary, 4 other), copied by splits.
    pub(crate) pair_class: Flat<u8>,
    /// Per pair: the names of its way, when the network was built with
    /// them ([`BuildOptions::street_names`]), copied by splits.
    pub(crate) names: Option<names::StreetNames>,
    /// Tolls, ferries, unpaved streets and surfaces, when the network was
    /// built with them ([`BuildOptions::road_features`]), copied by splits.
    pub(crate) features: Option<features::RoadFeatures>,
    /// R5 `StreetLayer.envelope`: the OSM nodes of every way segment an edge
    /// was attempted for, as `(min_lat, max_lat, min_lon, max_lon)` in node
    /// fixed-point degrees; `None` when no node was seen.
    pub(crate) envelope: Option<(i32, i32, i32, i32)>,
    /// Per pair: intermediate geometry `geom[a..b]` for `pair_geom[k] = [a, b]`,
    /// as `[lat, lon]` fixed-point, in forward order. A split appends the new
    /// geometry and moves the range.
    pub(crate) pair_geom: Flat<[u32; 2]>,
    pub(crate) geom: Flat<[i32; 2]>,
    /// Per pair: bearing leaving the first point and entering the last one,
    /// in binary radians (R5 brads).
    pub(crate) pair_in_brad: Flat<i8>,
    pub(crate) pair_out_brad: Flat<i8>,

    /// Per directed edge: flags and car speed in cm/s.
    pub(crate) edge_flags: Flat<u32>,
    pub(crate) edge_speed_cms: Flat<i16>,

    /// Outgoing edges of each vertex: `out_edges[out_offsets[v]..out_offsets[v + 1]]`.
    pub(crate) out_offsets: Flat<u32>,
    pub(crate) out_edges: Flat<u32>,
    /// Incoming edges of each vertex.
    pub(crate) in_offsets: Flat<u32>,
    pub(crate) in_edges: Flat<u32>,

    /// Spatial index over the forward edges, for linking.
    pub(crate) index: link::EdgeIndex,

    /// Car turn restrictions.
    pub(crate) restrictions: Restrictions,
    /// The restrictions of reverse car searches: R5 turns each `only_`
    /// restriction into `no_` ones for them (`addReverseTurnRestriction`).
    pub(crate) reverse_restrictions: Restrictions,
    /// `[from_edge, restriction index]`, sorted: restrictions that start when
    /// a car enters an edge.
    pub(crate) restriction_starts: Flat<[u32; 2]>,

    /// The slope cost function the network was built with, and per
    /// directed edge its slope factor (empty without elevation): see
    /// [`crate::Elevation`].
    pub(crate) elevation: crate::Elevation,
    pub(crate) edge_slope: Flat<f32>,
    /// What looked wrong in the elevation raster (see
    /// [`StreetNetwork::elevation_warnings`]).
    pub(crate) elevation_warnings: Vec<String>,

    /// Contraction hierarchies built by street matrices, kept for later
    /// ones (see [`StreetEngine`]); a clone shares them.
    hierarchies: ch::Cache,
    /// Links of the cells of travel-time surface grids, kept for later
    /// surfaces; a clone shares them.
    pub(crate) grid_links: crate::isochrone::linkage::Cache,
    /// What the estimate of a car search toward a destination needs (the
    /// fastest car edge, the latitudes of the network), derived from the
    /// arrays on the first such search and kept; never saved.
    pub(crate) car_bound: std::sync::OnceLock<p2p::CarBound>,
    /// The hierarchy of the car trips from a place to another, when the
    /// network was built with it ([`BuildOptions::car_hierarchy`]); a clone
    /// shares it.
    pub(crate) car_hierarchy: Option<std::sync::Arc<car_hierarchy::CarHierarchy>>,
    /// Whether it has only what a car needs
    /// ([`BuildOptions::car_only`]; see [`car_only`]).
    pub(crate) car_only: bool,
}

/// The name of a street class code (`StreetNetwork::pair_class`).
pub(crate) fn class_name(class: u8) -> &'static str {
    match class {
        0 => "MOTORWAY",
        1 => "PRIMARY",
        2 => "SECONDARY",
        3 => "TERTIARY",
        _ => "OTHER",
    }
}

impl StreetNetwork {
    /// Number of vertices: street intersections and ends, split points,
    /// and the vertices of transit stops and park-and-ride connectors.
    pub fn n_vertices(&self) -> usize {
        self.v_lat.len()
    }

    /// Number of directed edges (two per street segment, one each way,
    /// whether or not a mode may use it).
    pub fn n_edges(&self) -> usize {
        self.edge_flags.len()
    }

    /// The slope cost function walking and cycling times use on this
    /// network: [`Elevation::None`](crate::Elevation::None) unless it was
    /// built with an elevation raster and a model (see
    /// [`BuildOptions::elevation`]).
    pub fn elevation(&self) -> crate::Elevation {
        self.elevation
    }

    /// Warnings about the elevation raster the network was built with
    /// (empty without one): samples whose value is stored wrapped around
    /// in 16-bit decimetres
    /// (beyond +/-3276.7 m, such as SRTM's -32768 voids, which become 0 m,
    /// and a no-data value of -9999, which becomes 3108.2 m) or equal to
    /// the raster's declared no-data value.
    /// And, in a raster not in EPSG:4326, the samples within nanometres of
    /// a boundary between pixels of different values, where the pixel read
    /// depends on the last bits of the projection (peabiru reads the same
    /// one on every machine).
    /// The core never prints them; the packages turn them into warnings.
    pub fn elevation_warnings(&self) -> &[String] {
        &self.elevation_warnings
    }

    /// Number of car turn restrictions read from OpenStreetMap and kept.
    pub fn n_restrictions(&self) -> usize {
        self.restrictions.len()
    }

    /// Drop the contraction hierarchies kept for street matrices and the
    /// grid linkages kept for surfaces: to be called by anything that
    /// changes the network's arrays (see the invariant on the fields).
    pub(crate) fn forget_kept(&mut self) {
        self.hierarchies = ch::Cache::default();
        self.grid_links = Default::default();
        self.car_bound = Default::default();
        self.car_hierarchy = None;
    }

    /// The bound the estimate of a car search toward a destination uses,
    /// computed on the first call (see [`p2p::CarBound`]).
    pub(crate) fn car_bound(&self) -> &p2p::CarBound {
        self.car_bound.get_or_init(|| p2p::CarBound::of(self))
    }

    /// Indices of the restrictions that start on edge `e`.
    #[inline]
    pub(crate) fn restrictions_starting_at(&self, e: u32) -> impl Iterator<Item = u32> + '_ {
        let lo = self.restriction_starts.partition_point(|&[f, _]| f < e);
        self.restriction_starts[lo..]
            .iter()
            .take_while(move |&&[f, _]| f == e)
            .map(|&[_, r]| r)
    }

    #[inline]
    pub(crate) fn edge_from(&self, e: usize) -> usize {
        let k = e / 2;
        (if e % 2 == 0 {
            self.pair_from[k]
        } else {
            self.pair_to[k]
        }) as usize
    }

    #[inline]
    pub(crate) fn edge_to(&self, e: usize) -> usize {
        let k = e / 2;
        (if e % 2 == 0 {
            self.pair_to[k]
        } else {
            self.pair_from[k]
        }) as usize
    }

    #[inline]
    pub(crate) fn out_edges(&self, v: usize) -> &[u32] {
        &self.out_edges[self.out_offsets[v] as usize..self.out_offsets[v + 1] as usize]
    }

    #[inline]
    pub(crate) fn in_edges(&self, v: usize) -> &[u32] {
        &self.in_edges[self.in_offsets[v] as usize..self.in_offsets[v + 1] as usize]
    }

    /// All points of a pair's forward geometry, vertices included, as
    /// `(lat, lon)` fixed-point.
    pub(crate) fn pair_points(&self, k: usize) -> impl Iterator<Item = (i32, i32)> + '_ {
        let v0 = self.pair_from[k] as usize;
        let v1 = self.pair_to[k] as usize;
        let [a, b] = self.pair_geom[k];
        let mid = &self.geom[a as usize..b as usize];
        std::iter::once((self.v_lat[v0], self.v_lon[v0]))
            .chain(mid.iter().map(|&[lat, lon]| (lat, lon)))
            .chain(std::iter::once((self.v_lat[v1], self.v_lon[v1])))
    }

    /// Bearing in whole degrees entering a directed edge (R5 `getInAngle`).
    #[inline]
    pub(crate) fn in_angle(&self, e: usize) -> i32 {
        let k = e / 2;
        if e % 2 == 0 {
            geom::brads_to_degrees(self.pair_in_brad[k])
        } else {
            geom::brads_to_degrees((self.pair_out_brad[k] as i32 + 128) as i8)
        }
    }

    /// Bearing in whole degrees leaving a directed edge (R5 `getOutAngle`).
    #[inline]
    pub(crate) fn out_angle(&self, e: usize) -> i32 {
        let k = e / 2;
        if e % 2 == 0 {
            geom::brads_to_degrees(self.pair_out_brad[k])
        } else {
            geom::brads_to_degrees((self.pair_in_brad[k] as i32 + 128) as i8)
        }
    }
}
