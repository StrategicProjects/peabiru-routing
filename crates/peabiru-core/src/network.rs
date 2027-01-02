//! The crate's central type, [`Network`], how it is built, and the
//! functions that route on it. The work of each function is done in its
//! module; this file holds the public signatures and their documentation.

use crate::assign::{AssignParams, DemandAssignment};
use crate::transit::layer::TransitLayer;
use crate::transit::matrix::TransitData;
use crate::{
    Accessibility, AccessibilityParams, BuildOptions, Destinations, DrivingParams, ExpandedMatrix,
    FareStructure, Itinerary, ItineraryNotes, ItineraryParams, Maneuver, MatchParams, MatchedTrace,
    Mode, NetworkError, OsrmParams, ParetoFrontier, RouteError, RouteParams, Snap, SnapParams,
    StreetEdgeAttributes, StreetEdges, StreetMatrix, StreetNetwork, StreetPosition, StreetVertices,
    SupplyParams, Trace, TransitMatrix, TransitModification, TransitParams, TransitPatterns,
    TransitRoutes, TransitScenarioSummary, TransitStops, TransitSupply, TransitVehicles,
    TravelTimeSurface, VehiclesParams,
};
use std::path::Path;
use std::sync::Arc;

/// A routable network: the street network built from an OpenStreetMap
/// extract and, when GTFS feeds were given, the public transport layer
/// built from them with its stops linked to those streets.
///
/// Every routing function of the crate takes a `&Network`. It is built once
/// ([`build_from_dir`], [`build_from_bytes`],
/// [`build_from_bytes_with_elevation`], or [`build_network`] for streets
/// only) and does not change afterwards, so it can be shared by threads
/// (`Network` is `Send` and `Sync`) and used for any number of calls. The
/// only state it keeps between calls are caches that make later calls
/// faster and never change their results (the contraction hierarchies of
/// [`street_travel_time_matrix`] and the grid links of
/// [`street_travel_time_surface`]); clones share them.
///
/// ```no_run
/// # fn main() -> Result<(), Box<dyn std::error::Error>> {
/// let network = peabiru_core::build_from_dir("r/inst/extdata/spo", &Default::default())?;
/// println!("{} street vertices", network.street().n_vertices());
/// if let Some(transit) = network.transit() {
///     println!("{} stops from {:?}", transit.n_stops(), transit.feed_ids());
/// }
/// for w in network.build_warnings() {
///     eprintln!("warning: {w}");
/// }
/// # Ok(())
/// # }
/// ```
#[derive(Clone)]
pub struct Network {
    /// Held by reference count, as the walking tables and the large
    /// tables of the layer are: a clone, and a network derived from this
    /// one ([`apply_transit_scenario`](crate::apply_transit_scenario)),
    /// hold the same streets, not a copy.
    street: Arc<StreetNetwork>,
    /// Empty without feeds.
    layer: TransitLayer,
    /// Made once the stops are linked, when there is at least one feed.
    data: Option<Arc<TransitData>>,
    /// The caller's notes, by key, in the order of the keys.
    notes: Vec<(String, String)>,
    /// What the modifications of the scenarios it was derived with did
    /// (see `crate::transit_scenario`); no rows for a network as built.
    scenario: TransitScenarioSummary,
    /// The saved network it was opened from, or that the one it was derived
    /// from was, when that is used in place (see `crate::flat`).
    pub(crate) owner: Option<crate::flat::Owner>,
}

/// Why a network for cars alone refuses the other modes.
const CAR_ONLY: &str = "it was built for cars alone (car_only)";

impl std::fmt::Debug for Network {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Network")
            .field("vertices", &self.street.n_vertices())
            .field("edges", &self.street.n_edges())
            .field("elevation", &self.street.elevation())
            .field("feeds", &self.layer.feed_ids())
            .field("stops", &self.layer.n_stops())
            .finish()
    }
}

impl Network {
    /// A network of `street` and `layer`, whose stops are already linked to
    /// those streets.
    pub(crate) fn new(street: StreetNetwork, layer: TransitLayer) -> Self {
        let data =
            (!layer.feed_ids().is_empty()).then(|| Arc::new(TransitData::new(&street, &layer)));
        Network {
            street: Arc::new(street),
            layer,
            data,
            notes: Vec::new(),
            scenario: TransitScenarioSummary::default(),
            owner: None,
        }
    }

    /// [`Network::new`], with what `opts` asks to be made once the rest of
    /// the network is there (and what building it took is given back).
    fn built(
        street: StreetNetwork,
        layer: TransitLayer,
        opts: &BuildOptions,
    ) -> Result<Self, NetworkError> {
        let mut net = Network::new(street, layer);
        // (after the stops: they cut the streets that they are on)
        if opts.road_features {
            // the streets of a network just built are held once, so they are
            // not copied, here or below
            Arc::make_mut(&mut net.street).find_large_parts();
        }
        if opts.car_hierarchy {
            let made = net.make_car_hierarchy(opts.n_threads, &opts.cancel, |_, _| ());
            made.ok_or_else(NetworkError::cancelled)?;
        }
        Ok(net)
    }

    /// Make the hierarchy of the car trips and keep it; `None`, and the
    /// network as it was, when `cancel` is cancelled.
    pub(crate) fn make_car_hierarchy(
        &mut self,
        n_threads: usize,
        cancel: &crate::CancelToken,
        progress: impl FnMut(usize, usize),
    ) -> Option<crate::street::car_hierarchy::Made> {
        use crate::street::car_hierarchy::CarHierarchy;
        let (h, made) = CarHierarchy::of(&self.street, n_threads, cancel, progress)?;
        // the streets of a network just built or read are held once, so
        // they are not copied
        Arc::make_mut(&mut self.street).car_hierarchy = Some(Arc::new(h));
        Some(made)
    }

    /// A network of parts read from a saved one (see `crate::saved`),
    /// with the walking tables, the notes (in the order of their keys,
    /// each key once) and the summary of its scenarios that were saved
    /// with them.
    pub(crate) fn from_parts(
        street: StreetNetwork,
        layer: TransitLayer,
        data: Option<TransitData>,
        notes: Vec<(String, String)>,
        scenario: TransitScenarioSummary,
    ) -> Self {
        // every field by name: a field added to the network and not saved
        // does not compile here
        Network {
            street: Arc::new(street),
            layer,
            data: data.map(Arc::new),
            notes,
            scenario,
            owner: None,
        }
    }

    /// This network with another timetable: `layer`, a copy of this
    /// network's layer whose patterns were changed (same stops, same
    /// links to the streets), and the summary of the scenarios that made
    /// it. The streets and the walking tables are this network's, by
    /// reference count.
    pub(crate) fn derived(&self, layer: TransitLayer, scenario: TransitScenarioSummary) -> Self {
        Network {
            street: Arc::clone(&self.street),
            layer,
            data: self.data.clone(),
            notes: self.notes.clone(),
            scenario,
            owner: self.owner.clone(),
        }
    }

    /// This network with other public transport, as a scenario with new
    /// stops, routes or ways leaves it: its own streets when the scenario
    /// linked stops to a copy of them (this network's otherwise), the
    /// layer and its walking tables.
    pub(crate) fn derived_with(
        &self,
        street: Option<StreetNetwork>,
        layer: TransitLayer,
        data: TransitData,
        scenario: TransitScenarioSummary,
    ) -> Self {
        let own = |mut street: StreetNetwork| {
            // the streets cut are more, and a part of them may now be large
            street.find_large_parts();
            Arc::new(street)
        };
        Network {
            street: street.map_or_else(|| Arc::clone(&self.street), own),
            layer,
            data: Some(Arc::new(data)),
            notes: self.notes.clone(),
            scenario,
            owner: self.owner.clone(),
        }
    }

    /// Change the streets of a network that is not shared.
    #[cfg(test)]
    pub(crate) fn edit_streets(&mut self, change: impl FnOnce(&mut StreetNetwork)) {
        change(Arc::get_mut(&mut self.street).expect("streets of one network"));
    }

    /// The streets, held by reference count.
    pub(crate) fn street_arc(&self) -> &Arc<StreetNetwork> {
        &self.street
    }

    /// Whether the two networks hold the same streets in memory, and the
    /// same walking distances from the stops (not copies of them).
    #[cfg(test)]
    pub(crate) fn shares_streets_and_trees_with(&self, other: &Network) -> bool {
        let trees = match (&self.data, &other.data) {
            (Some(a), Some(b)) => crate::shared::Shared::ptr_eq(&a.trees, &b.trees),
            (None, None) => true,
            _ => false,
        };
        Arc::ptr_eq(&self.street, &other.street) && trees
    }

    /// The summary of the scenarios the network was derived with.
    pub(crate) fn scenario(&self) -> &TransitScenarioSummary {
        &self.scenario
    }

    /// Whether the two networks hold the same streets and the same
    /// walking tables in memory (not copies of them).
    #[cfg(test)]
    pub(crate) fn shares_streets_with(&self, other: &Network) -> bool {
        let tables = match (&self.data, &other.data) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        Arc::ptr_eq(&self.street, &other.street) && tables
    }

    /// The note kept with the network under `key`, if any (see
    /// [`Network::set_note`]).
    pub fn note(&self, key: &str) -> Option<&str> {
        self.notes
            .binary_search_by(|(k, _)| k.as_str().cmp(key))
            .ok()
            .map(|i| self.notes[i].1.as_str())
    }

    /// Keep a text with the network under `key`, in place of any note
    /// already there. Notes are for the caller's own use: no function
    /// reads them, and they are saved with the network and read back with
    /// it ([`Network::save`], [`Network::to_bytes`]). The packages keep
    /// there what they know about a network besides its data (`data_path`,
    /// the directory it was built from, and `has_tif`, whether that
    /// directory held an elevation raster), so that a network saved from
    /// one of them is whole when read back, in any of them.
    pub fn set_note(&mut self, key: &str, value: &str) {
        match self.notes.binary_search_by(|(k, _)| k.as_str().cmp(key)) {
            Ok(i) => self.notes[i].1 = value.to_string(),
            Err(i) => self.notes.insert(i, (key.to_string(), value.to_string())),
        }
    }

    /// The notes, in the order of their keys.
    pub(crate) fn notes(&self) -> &[(String, String)] {
        &self.notes
    }

    /// The street network: its size, box and elevation, as
    /// [`StreetNetwork`]'s methods report them.
    pub fn street(&self) -> &StreetNetwork {
        &self.street
    }

    /// Whether the network keeps the names of its streets, for
    /// [`street_edge_attributes`] to give: whether it was built with
    /// [`BuildOptions::street_names`], or read from the file of one that
    /// was.
    pub fn has_street_names(&self) -> bool {
        self.street.names.is_some()
    }

    /// Whether the network has the hierarchy of the car trips, by which
    /// car itineraries and driving directions are found: whether it was
    /// built with [`BuildOptions::car_hierarchy`], or read from the file of
    /// one that was.
    pub fn has_car_hierarchy(&self) -> bool {
        self.street.car_hierarchy.is_some()
    }

    /// Whether the network knows its tolls, ferries and unpaved streets, for
    /// car trips to keep off and to count ([`RoadFeature`](crate::RoadFeature)):
    /// whether it was built with [`BuildOptions::road_features`], or read from
    /// the file of one that was.
    pub fn has_road_features(&self) -> bool {
        self.street.features.is_some()
    }

    /// Whether the network has only what a car needs: whether it was built
    /// with [`BuildOptions::car_only`], or read from the file of one that
    /// was. The functions that route on foot, by bicycle or by public
    /// transport then return [`RouteError::Invalid`].
    pub fn is_car_only(&self) -> bool {
        self.street.car_only
    }

    /// The public transport layer, `None` when the network was built
    /// without GTFS feeds (then the functions that route by public
    /// transport return [`RouteError::Invalid`]).
    pub fn transit(&self) -> Option<&TransitLayer> {
        self.data.as_ref().map(|_| &self.layer)
    }

    /// The warnings of the build, one per line, for the caller to show: one
    /// per GTFS feed built from in spite of its GTFS errors of priority
    /// `HIGH` (with [`BuildOptions::ignore_gtfs_errors`]; see
    /// [`TransitLayer::feed_warnings`]), then those about the elevation raster
    /// (see [`StreetNetwork::elevation_warnings`]). Empty for a clean build.
    pub fn build_warnings(&self) -> Vec<String> {
        let mut w = match self.transit() {
            Some(t) => t.feed_warnings(),
            None => Vec::new(),
        };
        w.extend(self.street.elevation_warnings().iter().cloned());
        w
    }

    /// The layer, empty without feeds.
    pub(crate) fn layer(&self) -> &TransitLayer {
        &self.layer
    }

    /// The layer and its data, `None` without feeds.
    pub(crate) fn transit_pair(&self) -> Option<(&TransitLayer, &TransitData)> {
        self.data.as_deref().map(|d| (&self.layer, d))
    }

    /// The layer and its data, an error without feeds.
    pub(crate) fn transit_parts(&self) -> Result<(&TransitLayer, &TransitData), RouteError> {
        self.transit_pair().ok_or_else(|| {
            RouteError::Invalid(match self.is_car_only() {
                true => format!("the network has no public transport: {CAR_ONLY}"),
                false => "the network has no public transport (no GTFS feed)".into(),
            })
        })
    }

    /// An error if the network does not have the streets of `mode`.
    pub(crate) fn has_streets_for(&self, mode: Mode) -> Result<(), RouteError> {
        if !self.is_car_only() || mode == Mode::Car {
            return Ok(());
        }
        Err(RouteError::Invalid(format!(
            "the network has no streets for {}: {CAR_ONLY}",
            mode.r5_name()
        )))
    }

    /// [`Network::has_streets_for`], and an error too for a trip that may be
    /// by public transport on a network that can have none. (One that could
    /// and was given no feed goes on by its streets alone.)
    pub(crate) fn has_streets_and_transit(
        &self,
        mode: Mode,
        transit: bool,
    ) -> Result<(), RouteError> {
        self.has_streets_for(mode)?;
        match transit && self.is_car_only() {
            true => self.transit_parts().map(|_| ()),
            false => Ok(()),
        }
    }
}

/// Read an OpenStreetMap `.pbf` file and build the street network for
/// walking, cycling and driving, without
/// public transport ([`Network::transit`] is `None`; see [`build_from_dir`]
/// for a network with GTFS feeds).
///
/// A file that cannot be read or decoded, or that gives no street edge at
/// all (empty, a header only, or no routable way), is an error naming the
/// file.
/// [`BuildOptions::elevation`] needs a raster, so it is not used here
/// (see [`build_from_bytes_with_elevation`]).
///
/// The file is read a piece at a time, twice, and must not change until the
/// network is built.
pub fn build_network(
    path: impl AsRef<std::path::Path>,
    opts: &BuildOptions,
) -> Result<Network, NetworkError> {
    opts.check()?;
    let street = crate::street::build::build_network(path, opts)?;
    Network::built(street, TransitLayer::default(), opts)
}

/// Build a network from a directory holding one OpenStreetMap `.pbf` file
/// and any number of GTFS `.zip` feeds,
/// and link the stops to the streets; with [`BuildOptions::elevation`],
/// apply slope costs from the directory's `.tif` raster (see
/// [`build_from_bytes_with_elevation`] for the rasters supported).
///
/// Files are recognised by their extension in lower case only (`.pbf`,
/// `.zip`); with several `.pbf` files the last one listed is
/// used, and the feeds are loaded in the order the operating system lists
/// them (see [`build_from_bytes`]). A directory without GTFS
/// feeds gives a network without public transport ([`Network::transit`] is
/// `None`), good for street routing only.
///
/// The build fails when a feed has GTFS errors of priority
/// `HIGH`, or is one gtfs-lib cannot load at all
/// ([`NetworkError::high_priority_gtfs_errors`],
/// [`gtfs_errors`](crate::gtfs_errors)), unless
/// [`BuildOptions::ignore_gtfs_errors`] is set; what the build has to say
/// about the feeds and the raster is in [`Network::build_warnings`].
///
/// This reads the files and builds the network as [`build_from_bytes`]
/// does from the same bytes, with the feeds in the directory's order;
/// errors name the files by their path. The `.pbf` file is read a piece at a
/// time, twice, and must not change until the network is built.
pub fn build_from_dir(dir: impl AsRef<Path>, opts: &BuildOptions) -> Result<Network, NetworkError> {
    opts.check()?;
    let (street, layer) = crate::transit::build_from_dir(dir, opts)?;
    Network::built(street, layer, opts)
}

/// Build a network from data held in memory: the bytes of an OpenStreetMap
/// `.pbf` file and of any number of GTFS `.zip` feeds, each with its file
/// name. The network is the one [`build_from_dir`] builds from a directory
/// holding the same files, and the stops are linked to the streets in the
/// same way.
///
/// The feeds are loaded in the order of `feeds`. That order matters: the
/// stops, patterns and, where two feeds offer equally good trips, the
/// routes chosen follow it. [`build_from_dir`] loads them in the order the
/// operating system lists the directory, which differs from
/// one file system to another; to reproduce a network built from a
/// directory, pass the feeds in the order of its
/// [`TransitLayer::feed_reports`].
///
/// A feed's name stands for its file name: it names the feed in errors
/// and in [`FeedReport`](crate::FeedReport)s and, when the feed has no
/// `feed_info.feed_id`, gives its feed id (the name without a trailing
/// `.zip`), which prefixes its stop ids. Use the names the files have on
/// disk (such as `"poa_eptc.zip"`) and keep them distinct. Errors about
/// the `.pbf` data name it `OpenStreetMap data`. With no feeds, the network
/// has no public transport, good for street routing only.
///
/// The build fails when a feed has GTFS errors of priority
/// `HIGH`, or is one gtfs-lib cannot load at all
/// ([`NetworkError::high_priority_gtfs_errors`],
/// [`gtfs_errors`](crate::gtfs_errors)), unless
/// [`BuildOptions::ignore_gtfs_errors`] is set.
///
/// ```no_run
/// # fn main() -> Result<(), Box<dyn std::error::Error>> {
/// let pbf = std::fs::read("r/inst/extdata/spo/spo_osm.pbf")?;
/// let gtfs = std::fs::read("r/inst/extdata/spo/spo_gtfs.zip")?;
/// let opts = peabiru_core::BuildOptions::default();
/// let network = peabiru_core::build_from_bytes(&pbf, &[("spo_gtfs.zip", &gtfs)], &opts)?;
/// assert_eq!(network.transit().unwrap().feed_ids(), ["spo_gtfs"]);
/// # Ok(())
/// # }
/// ```
pub fn build_from_bytes(
    pbf: &[u8],
    feeds: &[(&str, &[u8])],
    opts: &BuildOptions,
) -> Result<Network, NetworkError> {
    opts.check()?;
    let (street, layer) = crate::transit::build_from_bytes(pbf, feeds, opts)?;
    Network::built(street, layer, opts)
}

/// [`build_from_bytes`] with an elevation raster: the bytes of a GeoTIFF
/// file, as [`build_from_dir`] reads the `.tif` file of a directory. The
/// slope costs of [`BuildOptions::elevation`] are applied to walking and
/// cycling (with [`Elevation::None`](crate::Elevation::None) the raster is
/// not read). Errors about the raster name it `elevation raster`.
///
/// The raster must be a GeoTIFF of one band of 8, 16 or 32-bit integers
/// or 32 or 64-bit floats, uncompressed or compressed with LZW,
/// Deflate or PackBits, north up, georeferenced by a tie point and a pixel
/// scale (what GDAL writes), in WGS 84 longitude and latitude (EPSG:4326)
/// or in another system whose coordinate transform peabiru computes
/// itself: SIRGAS 2000 (4674), SAD69 (4618), Corrego
/// Alegre 1970-72 (4225), their UTM zones used in Brazil, SIRGAS 2000 /
/// Brazil Polyconic (5880), WGS 84 / UTM (326xx, 327xx) and WGS 84 /
/// Pseudo-Mercator (3857). Other rasters are an error that says what to
/// change. In a system other than EPSG:4326, the pixel read for a sample
/// within nanometres of the boundary between two pixels of different
/// values (or of the raster's edge) depends on the last bits of the
/// projection's sines and cosines; peabiru computes them itself, bit
/// for bit the same way, so it reads the same pixel on every
/// machine, and counts such samples in
/// [`StreetNetwork::elevation_warnings`] (and so in
/// [`Network::build_warnings`]). A sample that falls on
/// the outer edge (inside the envelope, past the last pixel) is an error.
pub fn build_from_bytes_with_elevation(
    pbf: &[u8],
    feeds: &[(&str, &[u8])],
    raster: &[u8],
    opts: &BuildOptions,
) -> Result<Network, NetworkError> {
    opts.check()?;
    let (street, layer) =
        crate::transit::build_from_bytes_with_elevation(pbf, feeds, raster, opts)?;
    Network::built(street, layer, opts)
}

/// Street travel-time matrix in whole minutes by walking, cycling or
/// driving, a single street mode from door to door.
/// Points are `(lat, lon)` degrees. [`RouteError::Invalid`] when the
/// parameters are invalid (see [`RouteParams::validate`]),
/// [`RouteError::Cancelled`] when `params.cancel` is cancelled before the
/// matrix is complete.
///
/// `params.engine` chooses how the matrix is computed (see
/// [`StreetEngine`](crate::StreetEngine)); the result is the same either
/// way. A contraction hierarchy built here is kept with the network and
/// makes later matrices of the same mode and speeds faster.
pub fn street_travel_time_matrix(
    network: &Network,
    origins: &[(f64, f64)],
    destinations: &[(f64, f64)],
    mode: Mode,
    params: &RouteParams,
) -> Result<StreetMatrix, RouteError> {
    network.has_streets_for(mode)?;
    crate::street::router::street_travel_time_matrix(
        &network.street,
        origins,
        destinations,
        mode,
        params,
    )
}

/// Public transport travel-time matrix: walking (by default) to, between
/// and from public transport, over a departure window (see
/// [`TransitParams::transit_modes`], [`TransitParams::mode`] and
/// [`TransitParams::egress_mode`]). Points are `(lat, lon)` degrees.
/// [`RouteError::Invalid`] when the network has no public transport or the
/// parameters are invalid (see [`TransitParams::validate`]),
/// [`RouteError::Cancelled`] when `p.cancel` is cancelled before every
/// origin is done.
pub fn transit_travel_time_matrix(
    network: &Network,
    origins: &[(f64, f64)],
    destinations: &[(f64, f64)],
    p: &TransitParams,
) -> Result<TransitMatrix, RouteError> {
    let (layer, data) = network.transit_parts()?;
    crate::transit::matrix::transit_travel_time_matrix(
        &network.street,
        layer,
        data,
        origins,
        destinations,
        p,
    )
}

/// Accessibility by public transport (the modes, access and egress as in
/// [`transit_travel_time_matrix`]). Opportunity counts that are zero,
/// negative or NaN contribute nothing (`TravelTimeReducer.java:251-253`).
/// `p.percentiles` are the travel-time percentiles; `p.max_trip_duration`
/// and `p.max_walk_time` must already be the limits of the search (for
/// the step function `max_trip_duration` is the largest cutoff, set before
/// deriving the walk limit; see [`accessibility_trip_limits`](crate::accessibility_trip_limits)).
///
/// Every origin gets a value for every (opportunity, percentile, cutoff),
/// 0 when nothing is reachable or the origin cannot be linked. Points are
/// `(lat, lon)` degrees. [`RouteError::Invalid`] when the network has no
/// public transport, or the parameters, cutoffs or opportunity columns are
/// invalid, [`RouteError::Cancelled`] when `p.cancel` is cancelled before
/// every origin is done.
pub fn transit_accessibility(
    network: &Network,
    origins: &[(f64, f64)],
    destinations: &Destinations,
    p: &TransitParams,
    a: &AccessibilityParams,
) -> Result<Accessibility, RouteError> {
    let (layer, data) = network.transit_parts()?;
    crate::transit::accessibility::transit_accessibility(
        &network.street,
        layer,
        data,
        origins,
        destinations,
        p,
        a,
    )
}

/// Accessibility by a street mode alone (`WALK`, `BICYCLE` or `CAR`): one unvarying travel time per
/// destination, so every percentile gets the same value
/// (`TravelTimeReducer.recordUnvaryingTravelTimeAtTarget`).
/// `params.max_trip_duration` is the search limit,
/// and `percentiles` are checked as
/// [`validate_percentiles`](crate::validate_percentiles) does.
/// Errors as [`transit_accessibility`].
pub fn street_accessibility(
    network: &Network,
    origins: &[(f64, f64)],
    destinations: &Destinations,
    mode: Mode,
    params: &RouteParams,
    percentiles: &[i32],
    a: &AccessibilityParams,
) -> Result<Accessibility, RouteError> {
    network.has_streets_for(mode)?;
    crate::transit::accessibility::street_accessibility(
        &network.street,
        origins,
        destinations,
        mode,
        params,
        percentiles,
        a,
    )
}

/// Every trip of the departure window, minute by minute, with the routes
/// ridden: per origin, the rows ordered by destination, departure minute
/// and draw. For each departure minute
/// the transit records come first in `PATH_ORDER`, numbered 1.., then the
/// remaining draws repeat the walk-only record (or an unreachable, NA one)
/// up to the draws per minute (`populateTravelTimesBreakdown`). A
/// destination with no record at all has no rows. Points are `(lat, lon)`
/// degrees; `p.percentiles` are not used.
///
/// [`RouteError::Invalid`] when the network has no public transport, the
/// parameters are invalid (see [`TransitParams::validate`]) or there are
/// more than 5,000 destinations;
/// [`RouteError::Cancelled`] when `p.cancel` is cancelled before every
/// origin is done.
pub fn expanded_travel_time_matrix(
    network: &Network,
    origins: &[(f64, f64)],
    destinations: &[(f64, f64)],
    p: &TransitParams,
) -> Result<ExpandedMatrix, RouteError> {
    let (layer, data) = network.transit_parts()?;
    crate::transit::expanded::expanded_travel_time_matrix(
        &network.street,
        layer,
        data,
        origins,
        destinations,
        p,
    )
}

/// The latest trip that arrives by a given time. `p` must already hold the
/// departure side of the search: the service date and departure from
/// [`arrival_departure`](crate::arrival_departure) and
/// `time_window = max_trip_duration`. For each
/// destination the latest departure minute with a record arriving by
/// `departure + max_trip_duration` wins: its first transit record in
/// `PATH_ORDER`, else the walk-only record (`filterLatestBeforeArrivalTime`,
/// offs 31-266). At most one row per destination. Errors as
/// [`expanded_travel_time_matrix`], and [`RouteError::Invalid`] when
/// `p.time_window` is not `p.max_trip_duration`.
pub fn arrival_travel_time_matrix(
    network: &Network,
    origins: &[(f64, f64)],
    destinations: &[(f64, f64)],
    p: &TransitParams,
) -> Result<ExpandedMatrix, RouteError> {
    let (layer, data) = network.transit_parts()?;
    crate::transit::expanded::arrival_travel_time_matrix(
        &network.street,
        layer,
        data,
        origins,
        destinations,
        p,
    )
}

/// Travel-time surface by a street mode alone (`WALK`, `BICYCLE` or `CAR`),
/// the first step of a polygon isochrone: one
/// travel time per cell, the same at every percentile. The grid is
/// [`WebMercatorGrid::for_network`](crate::WebMercatorGrid::for_network) at
/// `zoom` (9 to 12). `params.max_trip_duration` is the search limit (for
/// isochrones, the largest cutoff plus 10 minutes).
/// Points are `(lat, lon)` degrees; an origin that cannot be linked reaches
/// nothing. [`RouteError::Invalid`] for invalid parameters, percentiles
/// (see [`validate_percentiles`](crate::validate_percentiles)) or zoom,
/// [`RouteError::Cancelled`] when `params.cancel` is cancelled.
///
/// Most of a first call from a few origins is linking the grid's cells to
/// the streets. The network keeps those links for later surfaces on the
/// same grid and mode (public transport
/// surfaces walk, so they share the walking ones): up to 9 grids and
/// modes, the least recently used dropped first beyond 64 MiB, at 40
/// bytes a cell (6.2 MiB for the Porto Alegre sample at zoom 12, 0.4 MiB
/// at zoom 10). Clones of the network share them.
pub fn street_travel_time_surface(
    network: &Network,
    origins: &[(f64, f64)],
    mode: Mode,
    params: &RouteParams,
    percentiles: &[i32],
    zoom: i32,
) -> Result<TravelTimeSurface, RouteError> {
    network.has_streets_for(mode)?;
    crate::isochrone::street_travel_time_surface(
        &network.street,
        origins,
        mode,
        params,
        percentiles,
        zoom,
    )
}

/// Travel-time surface by public transport (its modes, access and egress
/// as in [`TransitParams`]), at each of
/// `p.percentiles` over the departure window. `p.max_trip_duration` is the
/// search limit (for isochrones, the largest cutoff plus 10 minutes). Otherwise as
/// [`street_travel_time_surface`], and [`RouteError::Invalid`] when the
/// network has no public transport.
pub fn transit_travel_time_surface(
    network: &Network,
    origins: &[(f64, f64)],
    p: &TransitParams,
    zoom: i32,
) -> Result<TravelTimeSurface, RouteError> {
    let (layer, data) = network.transit_parts()?;
    crate::isochrone::transit_travel_time_surface(&network.street, layer, data, origins, p, zoom)
}

/// The street edges of the network, one row per directed edge (see
/// [`StreetEdges`]).
pub fn street_edges(network: &Network) -> StreetEdges {
    crate::isochrone::street_edges(&network.street)
}

/// The name, number, destination, class and length of the street edges
/// `edge_ids`, one row each, in the order given (an edge given twice has
/// two rows): what a driving instruction says of the streets of an
/// itinerary, whose edges are in
/// [`ItineraryLeg::edge_ids`](crate::ItineraryLeg::edge_ids) (with
/// [`ItineraryParams::osm_link_ids`]). See [`StreetEdgeAttributes`] for the
/// columns. An itinerary lists the edges it starts and ends on, travelled
/// only in part, and of a roundabout the first edge travelled alone, so
/// the lengths given here do not add up to its distance.
///
/// The texts are those of a network built with
/// [`BuildOptions::street_names`]; on any other they are all `None`, and
/// [`StreetEdgeAttributes::ramp`] is all `false`
/// ([`Network::has_street_names`] tells the two apart).
///
/// On a network built with [`BuildOptions::road_features`] the surface of
/// each street and whether it has a toll, is a ferry or is unpaved are there
/// too.
///
/// The ids are those of this network's directed edges, from 0 to
/// [`StreetNetwork::n_edges`] less 1. A network built from other data, or
/// a scenario that adds stops to this one, numbers its edges its own way:
/// give the edges of an itinerary to the network that routed it.
/// [`RouteError::Invalid`] for an id that is not one of them.
///
/// ```no_run
/// # fn main() -> Result<(), Box<dyn std::error::Error>> {
/// use peabiru_core::{build_from_dir, detailed_itineraries, street_edge_attributes};
/// let mut build = peabiru_core::BuildOptions::default();
/// build.street_names = true;
/// let network = build_from_dir("r/inst/extdata/spo", &build)?;
///
/// let mut params = peabiru_core::ItineraryParams::default();
/// params.mode = peabiru_core::Mode::Car;
/// params.osm_link_ids = true;
/// let (from, to) = ([(-23.5563, -46.6290)], [(-23.5677, -46.6421)]);
/// let trips = detailed_itineraries(&network, &from, &to, &params)?;
/// let streets = street_edge_attributes(&network, &trips[0][0].legs[0].edge_ids)?;
/// for (name, length) in streets.name.iter().zip(&streets.length_m) {
///     println!("{} ({length} m)", name.as_deref().unwrap_or("(no name)"));
/// }
/// # Ok(())
/// # }
/// ```
pub fn street_edge_attributes(
    network: &Network,
    edge_ids: &[u32],
) -> Result<StreetEdgeAttributes, RouteError> {
    crate::inspect::street_edge_attributes(&network.street, edge_ids)
}

/// Detailed itineraries between each origin and the destination of the
/// same index (`origins[i]` to `destinations[i]`, `(lat, lon)` degrees; pair the
/// points beforehand for every origin to every destination): per pair its
/// itineraries (the trip by the street mode alone first, then by number
/// of legs and duration), none when no trip is found.
///
/// Without public transport (`p.transit_modes` empty) the itinerary is the
/// street path by `p.mode`. With it, the network must have public transport;
/// with `shortest_path` and no fare structure the result is the faster of
/// the direct trip and the fastest public transport trip over the window
/// (FastRaptor), otherwise the trips McRAPTOR finds, with their fares when
/// `p.fare_structure` is given.
///
/// A point away from the streets is reached on foot (at `p.walk_speed`,
/// whatever the mode) from where it meets the nearest street, at both ends
/// of a trip: the duration and distance of the trip by the street mode
/// alone count the walk from the origin to the street and from the street
/// to the destination, so that on foot it takes the time of
/// [`street_travel_time_matrix`](crate::street_travel_time_matrix) within a second
/// (which gives whole minutes, rounded down); a public transport trip
/// counts them in its first and last legs. The lines run along the
/// streets. By car, the trip by the street mode alone takes the fastest
/// route: the time of the street matrix but for the turn from the last
/// street onto the destination's street segment, which the itinerary
/// counts and the matrix does not (up to 90 seconds).
/// Between two points on the same street segment the trip by the street mode
/// goes straight along the segment when the mode may travel it in that
/// direction and that is faster than going to an end of the segment and back (a
/// bicycle is walked along a segment it may not ride), as the matrices do; its
/// line is then the piece of the segment between the two points.
///
/// On a network with frequency-based trips (GTFS `frequencies.txt`;
/// [`TransitLayer::has_frequencies`](crate::TransitLayer::has_frequencies))
/// public transport is routed with expected waits and no random draws, by
/// the search of [`trip_options`](crate::trip_options): a frequency-based vehicle is boarded at
/// its expected time, the minimum time to board (a minute, as for any
/// ride) plus half the headway after the traveller reaches the stop, or
/// half a headway after the start of the period if that is later, when
/// that is within the period; with `exact_times = 1` its departures are
/// scheduled ones (`start`, `start + headway`, ... before `end`), boarded
/// as those of any scheduled trip. With `shortest_path` the itinerary is
/// the fastest option of [`trip_options`](crate::trip_options) on total time over the departure
/// minutes of the window (within `max_fare` with a fare structure);
/// without it, the trip by the street mode alone and the fastest trip of
/// each departure minute (with a fare structure, the trips of each minute
/// not dominated on time and fare), one per sequence of routes, and
/// `suboptimal_minutes` must be 0. Turn
/// restrictions are read there as OpenStreetMap states them. The rides
/// boarded at an expected time are marked
/// ([`ItineraryLeg::expected_wait`](crate::ItineraryLeg::expected_wait)),
/// and [`ItineraryNotes::expected_waits`] is set.
///
/// Errors: invalid parameters, `suboptimal_minutes` above 0 on a network
/// with frequency-based trips, cancellation, and the rare cases noted in
/// the error message that cannot be routed reproducibly. The notes of
/// [`detailed_itineraries_noted`] are dropped.
pub fn detailed_itineraries(
    network: &Network,
    origins: &[(f64, f64)],
    destinations: &[(f64, f64)],
    p: &ItineraryParams,
) -> Result<Vec<Vec<Itinerary>>, RouteError> {
    detailed_itineraries_noted(network, origins, destinations, p).map(|(its, _)| its)
}

/// [`detailed_itineraries`], with the notes the packages turn into
/// warnings.
pub fn detailed_itineraries_noted(
    network: &Network,
    origins: &[(f64, f64)],
    destinations: &[(f64, f64)],
    p: &ItineraryParams,
) -> Result<(Vec<Vec<Itinerary>>, ItineraryNotes), RouteError> {
    network.has_streets_and_transit(p.mode, !p.transit_modes.is_empty())?;
    crate::itinerary::detailed_itineraries_noted(
        &network.street,
        network.transit_pair(),
        origins,
        destinations,
        p,
    )
}

/// Driving directions from each origin to the destination of the same index
/// (`origins[i]` to `destinations[i]`, `(lat, lon)` degrees; pair the points
/// beforehand for every origin to every destination): per pair, one
/// [`Maneuver`] for each thing a driver is told on the way, `depart` first
/// and `arrive` last; none when there is no car trip.
///
/// The way is the fastest one. Each point meets the nearest street that a
/// car may use, be it one-way: within 300 m or, when there is none, within
/// 1,600 m. The car leaves a one-way street, and arrives by it, in its
/// direction, going round where the destination is behind; at the junction
/// where the street starts or ends, getting to the junction is enough.
/// Likewise a car whose place on the street is a junction, as it is when the
/// nearest place to the origin is a corner, leaves by any of the streets that
/// it may enter there, whichever serves the trip best, and has come by none:
/// no turn costs it anything nor is forbidden. Motorways, tunnels and covered
/// ways are driven but not met; the ramps of motorways are.
///
/// A destination on a one-way street that no trip gets to within the time
/// limits (nothing leads into the street, or only a long way round) is looked
/// for once more, on the nearest street with two ways: the place of the
/// `arrive` row is then on that street. When there is no trip to it either,
/// the pair has none. With [`DrivingParams::avoid`], this comes after all that
/// can be given up: a trip to the street of the destination that has to break
/// the ban, and says so, is given before one to another street that keeps it.
///
/// A car already under way may also be on a motorway or in a tunnel, and on
/// the farther side of an avenue. With its bearing
/// ([`DrivingParams::bearings`]) the origin is on the street that suits its
/// place and its bearing best, as [`snap_to_street`] says, and the trip sets
/// off in the direction it is going.
///
/// [`detailed_itineraries`], the matrices and the other functions of car
/// trips but [`match_trace`] leave out the one-way streets too: their points
/// meet the nearest street with two ways.
/// So where both points of a pair meet the same streets by either rule, and
/// the origin is not at a junction, the way is that of the car itinerary of
/// [`detailed_itineraries`] with the same parameters; where a one-way street
/// is nearer, the two trips have other ends and other seconds. From a
/// junction an itinerary leaves along the one street that the point meets, or
/// turns from it, and may take longer.
///
/// The distances, the durations and the lines are of what is driven: the
/// metres and the seconds along the streets, from the place where the origin
/// meets its street to the one where the destination meets its own. The way
/// between each point and its street is in none of them, so that from a
/// point to itself there are 0 m and 0 s. [`detailed_itineraries`] and the
/// travel time matrices do count it, on foot at their own `walk_speed`, and
/// their times are longer by it: those of an itinerary along the same way are
/// the durations of the pair and the whole seconds of each of the two
/// stretches. An itinerary also has the metres of both in its distance, and
/// the whole of its first and last street segments in its distance and line.
///
/// The limits, [`DrivingParams::max_trip_duration`] and
/// [`DrivingParams::max_car_time`], are of the time driven too: a pair has
/// maneuvers when their durations add up to the lower of the two, or to less.
/// In [`detailed_itineraries`] and the travel time matrices the parameters of
/// the same names are of the time from point to point, the two stretches
/// included, so that a pair may have directions and no itinerary within the
/// same limit.
///
/// A junction gets a maneuver when there is something to say: not at a bend
/// where no other street meets, nor where the way goes on as anyone would
/// expect, as along a road that a ramp leaves. Where other streets meet and
/// a car may take none of them, only a turn of more than 40 degrees is told.
/// The ramps are those of motorways and trunk roads (`motorway_link`,
/// `trunk_link`); the links of lesser roads are streets like others.
/// Junctions a few metres apart that a driver takes for
/// one (a slip lane, the two carriageways of a divided road, two side
/// streets not quite in front of each other) get one maneuver or none. A
/// street that changes name with no turn is told when the new one is
/// followed for 200 m or more, and not when the road keeps its number.
/// Nothing is told at a junction less than 1 m from where the drive starts
/// or ends: the car departs along the street it drives away by, and arrives
/// along the one it drives up by. Turn
/// restrictions over a single junction count when looking for other ways to
/// go; those through a street in between do not.
///
/// No text is given: the type and the modifier are words of a fixed list
/// ([`ManeuverType`](crate::ManeuverType),
/// [`ManeuverModifier`](crate::ManeuverModifier)) to write the instructions
/// from, in any language.
///
/// The trips can keep off tolls, ferries and unpaved streets
/// ([`DrivingParams::avoid`], which says exactly what that means), and on a
/// network built with [`BuildOptions::road_features`] each maneuver has its
/// metres of each.
///
/// The streets must have names: [`RouteError::Invalid`] on a network built
/// without [`BuildOptions::street_names`]
/// ([`Network::has_street_names`]), as for invalid parameters.
///
/// # Memory
///
/// On a network with the car hierarchy ([`BuildOptions::car_hierarchy`]) the
/// memory of a call grows with the trips and not with the network. Across
/// Chile (1.7 million vertices, a file of 561 MB opened by
/// [`Network::open`]) a call of one pair takes at most, besides the network,
/// 66 KB for a trip of 6 km, 381 KB for one of 501 km and 1.9 MB for one of
/// 3,060 km, of which it gives back all but the maneuvers (9, 108 and 601
/// KB, most of it their lines). The pages of the file that the call reads
/// are 42, 119 and 233 MB; they are never written to, so that the system can
/// drop them and read them again.
///
/// The search, which answers on a network without the hierarchy and under a
/// scenario of car speeds, looks at up to the whole network. The first one
/// also makes tables of the whole network, which stay in the [`Network`]:
/// 212 MB for Chile while it makes them, 53 MB from then on. A
/// [`Scenario`](crate::Scenario) that changes anything also copies the tables
/// of the streets that it changes, whole. With
/// [`DrivingParams::hierarchy_only`] all these are errors.
///
/// ```no_run
/// # fn main() -> Result<(), Box<dyn std::error::Error>> {
/// use peabiru_core::{build_from_dir, driving_directions, BuildOptions, DrivingParams};
/// let mut build = BuildOptions::default();
/// build.street_names = true;
/// let network = build_from_dir("r/inst/extdata/spo", &build)?;
/// let (from, to) = ([(-23.5563, -46.6290)], [(-23.5477, -46.6421)]);
/// let trips = driving_directions(&network, &from, &to, &DrivingParams::default())?;
/// for m in &trips[0] {
///     let way = m.modifier.map_or("", |w| w.name());
///     let street = m.name.as_deref().unwrap_or("(no name)");
///     println!("{} {way}: {street}, {} m", m.r#type.name(), m.distance);
/// }
/// # Ok(())
/// # }
/// ```
pub fn driving_directions(
    network: &Network,
    origins: &[(f64, f64)],
    destinations: &[(f64, f64)],
    p: &DrivingParams,
) -> Result<Vec<Vec<Maneuver>>, RouteError> {
    crate::guidance::driving_directions(&network.street, origins, destinations, p)
}

/// The maneuvers of one pair (one element of what [`driving_directions`]
/// returns) as a JSON text shaped as the steps of OSRM's route answer, for
/// the programs that read those: `code`, two `waypoints` and one route with
/// one leg, whose steps are the maneuvers.
///
/// - `distance` and `duration` are the metres and seconds of the maneuvers
///   and their sums, whole numbers, all of them of what is driven; `weight`
///   is the duration.
/// - `geometry` is each maneuver's line, and those of the pair joined, in
///   the format of [`OsrmParams::geometry`](crate::OsrmParams::geometry).
/// - `summary` has the two streets with the most metres, in the order they
///   are driven.
/// - `name` is empty for a street without a name. `ref`, `destinations`
///   (`"number: places"`) and `exits` are there only when the street has
///   them, with the values of a tag apart by `", "` (`destinations`) or
///   `"; "`.
/// - `exit` is on both steps of a roundabout, the way in and the way out.
/// - `intersections` has the junction of the maneuver alone
///   ([`ManeuverJunction`](crate::ManeuverJunction)), not those driven past.
/// - A bearing there is not (before `depart`, after `arrive`) is 0.
///
/// A pair without maneuvers gives
/// `{"code":"NoRoute","message":"No route found between points"}`, whatever
/// the reason: no way for a car, a point far from any street, or a trip over
/// the time limit.
///
/// It is not all of what OSRM writes. There is no `distance` (from the
/// point to the street, which the maneuvers do not have) nor `hint` in the
/// waypoints, and no `voiceInstructions`, `bannerInstructions`, annotations,
/// lanes, pronunciations or `rotary` and `roundabout turn` types: every ring
/// is a `roundabout`. The text of the instructions, in any language, is left
/// to the program that reads the answer.
///
/// The steps are not always those OSRM would give for the same way. Here
/// every road that ends at another, to both sides, is an `end of road`,
/// which there is often a `turn`; a `new name` is told only when both the
/// name and the number change and the street is followed for 200 m, and
/// never for a street without either; two turns to opposite sides less than
/// 30 m apart that go straight on are one junction, not two steps; the
/// bearing of a ring is that at its junction, not further round it, so that
/// a `right` there can be a `slight right` here; and every way out of a ring
/// open to cars counts for `exit`, but for the service ways passed
/// (`highway=service`: driveways, car parks).
///
/// [`RouteError::Invalid`] when the maneuvers are not all those of one pair,
/// in order, or have no lines ([`DrivingParams::drop_geometry`]), lines that
/// do not go from each to the next, or places that are not longitudes and
/// latitudes in degrees.
///
/// ```no_run
/// # fn main() -> Result<(), Box<dyn std::error::Error>> {
/// # use peabiru_core::{build_from_dir, driving_directions, BuildOptions, DrivingParams};
/// use peabiru_core::{osrm_route, OsrmGeometry, OsrmParams};
/// # let mut build = BuildOptions::default();
/// # build.street_names = true;
/// # let network = build_from_dir("r/inst/extdata/spo", &build)?;
/// # let (from, to) = ([(-23.5563, -46.6290)], [(-23.5477, -46.6421)]);
/// let trips = driving_directions(&network, &from, &to, &DrivingParams::default())?;
/// let mut p = OsrmParams::default();
/// p.geometry = OsrmGeometry::Geojson;
/// println!("{}", osrm_route(&trips[0], &p)?);
/// # Ok(())
/// # }
/// ```
pub fn osrm_route(maneuvers: &[Maneuver], p: &OsrmParams) -> Result<String, RouteError> {
    crate::guidance::osrm::osrm_route(maneuvers, p)
}

/// Map matching: the streets that lines, or the points of GPS traces, follow
/// by car. One [`MatchedTrace`](crate::MatchedTrace) per trace, in the order
/// given, whatever the number of threads.
///
/// Of all the ways to drive by the points, the most likely is taken, by a
/// hidden Markov model (Newson and Krumm 2009,
/// [doi:10.1145/1653771.1653818](https://doi.org/10.1145/1653771.1653818)):
/// each point may be on any street open to cars within
/// [`radius`](crate::MatchParams::radius) metres, the 16 nearest places at
/// most, in either of the directions allowed; the nearer the likelier, by
/// [`gps_accuracy`](crate::MatchParams::gps_accuracy); and from one point to
/// the next the car takes the fastest way, with the turn costs and the turn
/// restrictions of the network, the likelier the closer its length is to the
/// straight line between the two. The points may be a few metres or some
/// kilometres apart, but between points far apart the fastest way is all
/// there is to go by (more than 1 km apart, of ways that take the same
/// seconds, the shortest).
///
/// A trace is in [`stretches`](crate::MatchedTrace::stretches): along the
/// streets, or gaps, where it keeps the line it came with. There is a gap at
/// the points with no street near enough; between two points with no way from
/// one to the other, or only one much longer than the straight line (more than
/// 100 m plus five times the larger of it and the median distance from one
/// point to the next) or than 200 km; and where the points cross a street
/// without following it. Of the places where the next point may be, those that
/// the car reaches later than the first of them, by more than half its time and
/// 3 minutes, are not taken. A trace on no street at all is one gap, not an
/// error. The distances are those driven, from the place of the first point of
/// a stretch to that of its last, where the points that noise puts before the
/// one or after the other are held, and a duration is the seconds a car takes
/// along the same way at the speeds of the network, turns included: the times
/// of a trace are not used.
///
/// For a line drawn along the streets, as that of an itinerary, a
/// `gps_accuracy` of 5 or less also keeps loops and side streets of a few tens
/// of metres, which 10, for the points of a phone, may take for errors of the
/// points: so it does with a car that turns round and goes back by less than
/// five times the accuracy. Points closer to each other than twice the accuracy
/// say nothing of where the car goes, and are placed on the way found by the
/// others, even where that is farther than the radius from them. What cannot be
/// told is which of two streets drawn one on the other was driven.
///
/// Turn restrictions that go through a street in between are only seen where
/// all of it is between two points that say where the car goes.
///
/// A trace is matched to the streets it follows, whatever they are: there is
/// nothing here to avoid tolls, ferries or unpaved streets with. Ferries
/// ([`BuildOptions::road_features`]) have no point of a trace on them.
///
/// [`RouteError::Invalid`] for a point that is not a latitude and a
/// longitude in degrees, a mode other than the car, parameters out of range
/// and, with [`directions`](crate::MatchParams::directions), a network built
/// without [`BuildOptions::street_names`].
///
/// # Memory
///
/// The ways between the points are searched around them, and the memory of a call grows with the number of points and
/// of the streets near them, not with the network, as long as the points
/// that place the car are at most 1 km apart. In Chile a trace of a point
/// per second takes at most, besides the network, 16 KB for a minute (a car
/// all but standing in a city), 846 KB for ten (8 km) and 5.2 MB for an hour
/// (92 km).
///
/// Between two such points more than 1 km apart (a tunnel, a phone that was
/// off) the search aims at the second one. On a network with the car
/// hierarchy ([`BuildOptions::car_hierarchy`]) it knows how far it is from
/// that, and a call with a gap of 1.5 km between two minutes of points takes
/// at most 159 KB, one of 5 km 340 KB. Without the hierarchy it needs tables
/// of the whole network, which give the same way: the first such gap of a
/// [`Network`] makes them and they stay in it, 212 MB for Chile while it
/// makes them, 53 MB from then on. Where that is too much, cut the trace
/// there and match the parts. A [`Scenario`](crate::Scenario) that changes
/// anything copies the tables of the streets that it changes, whole.
///
/// ```no_run
/// # fn main() -> Result<(), Box<dyn std::error::Error>> {
/// use peabiru_core::{build_from_dir, match_trace, read_traces, BuildOptions, MatchParams};
/// let network = build_from_dir("r/inst/extdata/spo", &BuildOptions::default())?;
/// let traces = read_traces("ride.gpx")?;
/// for trace in match_trace(&network, &traces, &MatchParams::default())? {
///     for s in trace.stretches.iter().filter(|s| s.matched) {
///         println!("{}: {} m on {} street edges", trace.id, s.distance, s.edge_ids.len());
///     }
/// }
/// # Ok(())
/// # }
/// ```
pub fn match_trace(
    network: &Network,
    traces: &[Trace],
    p: &MatchParams,
) -> Result<Vec<MatchedTrace>, RouteError> {
    crate::matching::match_trace(&network.street, traces, p)
}

/// A matched trace (one element of what [`match_trace`] returns, with
/// [`directions`](crate::MatchParams::directions)) as a JSON text shaped as
/// the answer of OSRM's match service, for the programs that read those.
///
/// - `matchings` has a route for each stretch along the streets, written as
///   [`osrm_route`] writes one, with a single leg from the first point of
///   the stretch to the last.
/// - `tracepoints` has one element for each point of the trace, `null` for
///   those of a gap: `name` and `location` of its place on the street,
///   `distance` from the point to it in metres, `matchings_index`, from 0,
///   and `waypoint_index`, 0 for the first point of the stretch, 1 for the
///   last and `null` for those between, which are not the ends of a leg.
///
/// A trace on no street gives
/// `{"code":"NoMatch","message":"Could not match the trace."}`.
///
/// It is not all of what OSRM writes: there is no `confidence` in the
/// routes, nor `alternatives_count` or `hint` in the tracepoints. What
/// [`osrm_route`] says of the steps holds here.
///
/// `network` is the one the trace was matched to. [`RouteError::Invalid`]
/// for a trace matched without directions or without lines
/// ([`drop_geometry`](crate::MatchParams::drop_geometry)), and for one of
/// another network when it shows.
///
/// ```no_run
/// # fn main() -> Result<(), Box<dyn std::error::Error>> {
/// # use peabiru_core::{build_from_dir, match_trace, read_traces, BuildOptions, MatchParams};
/// use peabiru_core::{osrm_match, OsrmParams};
/// # let mut build = BuildOptions::default();
/// # build.street_names = true;
/// # let network = build_from_dir("r/inst/extdata/spo", &build)?;
/// # let traces = read_traces("ride.gpx")?;
/// let mut p = MatchParams::default();
/// p.directions = true;
/// for trace in match_trace(&network, &traces, &p)? {
///     println!("{}", osrm_match(&network, &trace, &OsrmParams::default())?);
/// }
/// # Ok(())
/// # }
/// ```
pub fn osrm_match(
    network: &Network,
    trace: &MatchedTrace,
    p: &OsrmParams,
) -> Result<String, RouteError> {
    crate::matching::osrm::osrm_match(&network.street, trace, p)
}

/// The trade-off between travel time and fare. For every cutoff of `fare_cutoffs`, in the order given, the
/// travel times are those of the multi-criteria router (McRAPTOR, see
/// [`TransitParams::fare_structure`]) with `max_fare` set to the cutoff
/// (`p.max_fare` is not used); a destination and percentile gets a row at
/// each cutoff where its travel time differs from that of the previous
/// cutoff with a row, and is below `max_trip_duration`.
///
/// `p.fare_structure` is required. `draws_per_minute` is 1
/// whatever `p.draws_per_minute` says, so that `time_window` departure
/// times are sampled. With `p.transit_modes` empty the trip is by
/// `p.mode` alone: the
/// street travel time, the same at every cutoff, with
/// `p.max_trip_duration` as the limit (lower it to the mode's own limit
/// first); otherwise the network must have public transport
/// ([`RouteError::Invalid`]). Points are `(lat, lon)` degrees.
pub fn pareto_frontier(
    network: &Network,
    origins: &[(f64, f64)],
    destinations: &[(f64, f64)],
    p: &TransitParams,
    fare_cutoffs: &[f64],
) -> Result<ParetoFrontier, RouteError> {
    network.has_streets_for(p.mode)?;
    let transit = if p.transit_modes.is_empty() {
        None
    } else {
        Some(network.transit_parts()?)
    };
    crate::transit::pareto::pareto_frontier(
        &network.street,
        transit,
        origins,
        destinations,
        p,
        fare_cutoffs,
    )
}

/// Where each point (`(lat, lon)` degrees) snaps to the streets `mode` may
/// use: the nearest point of an edge within
/// `radius_m` metres, looked for first within 300 m when `radius_m` is
/// larger. `None` for a point with no such
/// edge. [`RouteError::Invalid`] for a negative or non-finite radius.
pub fn find_snap(
    network: &Network,
    points: &[(f64, f64)],
    radius_m: f64,
    mode: Mode,
) -> Result<Vec<Option<Snap>>, RouteError> {
    network.has_streets_for(mode)?;
    crate::inspect::find_snap(&network.street, points, radius_m, mode)
}

/// Where a car at a point (`lat`, `lon`, degrees) is on the streets: the
/// place on the nearest one a car may use, with the name and the bearing of
/// the street there. `None` when there is no street within 1,600 m.
///
/// The street is found as that of the origin of [`driving_directions`],
/// one-way streets included, so that a trip from the same point, with the
/// same bearing, starts at this place, in this direction. (Give it the point
/// and not the place: at a junction, the place is on every street that meets
/// there.)
///
/// Without a bearing it is the nearest street that a car may stop on: not a
/// motorway, a tunnel or a covered way, which only a car that moves is on.
///
/// With [`SnapParams::bearing`](crate::SnapParams::bearing), that of a car
/// that moves, the bearing chooses among the streets near the point:
///
/// - a street *agrees* when a direction it is open to cars in is within the
///   [`tolerance`](crate::Bearing::tolerance) of the bearing, at its place nearest
///   to the point. Motorways, tunnels and covered ways count when they agree;
/// - of the streets that agree, those at most three times the
///   [`accuracy`](crate::Bearing::accuracy) of the point farther from it than the
///   nearest street, and at most 100 m farther, are the candidates, and the
///   one of the least metres is taken: those from the point, and three times
///   the accuracy (100 m at most) for each 90 degrees between the bearings,
///   in proportion. So a street a little farther along the bearing of the car
///   comes before a nearer one that crosses, and before the other side of an
///   avenue, which does not agree at all;
/// - without a candidate it is the nearest street, as without a bearing, and
///   [`StreetPosition::bearing_agrees`](crate::StreetPosition::bearing_agrees)
///   is false.
///
/// The larger the accuracy, the farther the bearing may take the point from
/// the nearest street: give that of the fix.
///
/// See [`find_snap`] for the places of many points, of any mode and within
/// a radius of your own; [`match_trace`] places the points of a whole trace,
/// each with the others to go by.
///
/// One call looks only at the streets around the point, those within 300 m
/// and, when there are none, within 1,600 m. Whatever the size of the
/// network, it takes some tens of microseconds once these streets are in
/// memory, and less than 100 KB while it runs (20,000 places across Chile:
/// 33 microseconds on average with a bearing, 49 KB at most).
///
/// [`RouteError::Invalid`] for a point that is not a latitude and a
/// longitude in degrees and for a bearing out of range.
///
/// ```no_run
/// # fn main() -> Result<(), Box<dyn std::error::Error>> {
/// use peabiru_core::{snap_to_street, Bearing, Network, SnapParams};
/// let network = Network::open("sao-paulo.net")?;
/// let mut p = SnapParams::default();
/// p.bearing = Some(Bearing::new(135.0));
/// if let Some(at) = snap_to_street(&network, -23.5563, -46.6290, &p)? {
///     let street = at.name.as_deref().unwrap_or("(no name)");
///     println!("on {street}, heading {:.0} degrees", at.bearing);
/// }
/// # Ok(())
/// # }
/// ```
pub fn snap_to_street(
    network: &Network,
    lat: f64,
    lon: f64,
    p: &SnapParams,
) -> Result<Option<StreetPosition>, RouteError> {
    crate::inspect::snap_to_street(&network.street, lat, lon, p)
}

/// The street vertices at an end of some edge (see [`StreetVertices`]),
/// in the iteration order of the hash set they are
/// collected in while walking the edges, which is the same
/// on every platform: by bucket of the set's final table (the vertex
/// index spread as `h ^ (h >>> 16)`), and within a bucket in the
/// order they were added.
pub fn street_vertices(network: &Network) -> StreetVertices {
    crate::inspect::street_vertices(&network.street)
}

/// The transit stops of a network (see [`TransitStops`]): the position is
/// that of the stop's vertex in the street network, the stop's coordinates
/// rounded down to 1e-7 degrees. Empty for a network
/// without public transport.
pub fn transit_stops(network: &Network) -> TransitStops {
    match network.transit() {
        Some(layer) => crate::inspect::transit_stops(&network.street, layer),
        None => TransitStops::default(),
    }
}

/// The transit routes of a network (see [`TransitRoutes`]), none for a
/// network without public transport. [`RouteError::Invalid`] for a route
/// type that is not a GTFS route type (basic or extended).
pub fn transit_routes(network: &Network) -> Result<TransitRoutes, RouteError> {
    match network.transit() {
        Some(layer) => crate::inspect::transit_routes(&network.street, layer),
        None => Ok(TransitRoutes::default()),
    }
}

/// The trip patterns of a network and their timetables as tables (see
/// [`TransitPatterns`]): the patterns, the stops of each, the trips and,
/// with `stop_times`, the times of every trip at every stop (a large
/// table: one row per trip and stop). Empty tables for a network without
/// public transport. [`RouteError::Invalid`] for a route type that is not
/// a GTFS route type (basic or extended).
///
/// The tables join to the rides of itineraries: a ride's
/// [`pattern`](crate::ItineraryLeg::pattern),
/// [`board_stop_sequence`](crate::ItineraryLeg::board_stop_sequence) and
/// [`alight_stop_sequence`](crate::ItineraryLeg::alight_stop_sequence)
/// select the rows of [`PatternStops`](crate::PatternStops) from the stop
/// it boards at to the stop it alights at, the stops passed in between;
/// with its [`trip_id`](crate::ItineraryLeg::trip_id), the rows of
/// [`PatternStopTimes`](crate::PatternStopTimes) give the times at each.
pub fn transit_patterns(
    network: &Network,
    stop_times: bool,
) -> Result<TransitPatterns, RouteError> {
    match network.transit() {
        Some(layer) => crate::patterns::transit_patterns(&network.street, layer, stop_times),
        None => Ok(TransitPatterns {
            stop_times: stop_times.then(Default::default),
            ..Default::default()
        }),
    }
}

/// What the timetable offers on `date` (`yyyymmdd`), per route and
/// direction, route or trip pattern ([`SupplyParams::by`]) and time band
/// ([`SupplyParams::time_bands`]): trips, headways, running times, the
/// distance and speed of the line, vehicle-hours and vehicle-kilometres,
/// and a planning estimate of the cycle time and of the vehicles that keep
/// the headway (see [`TransitSupply`] for each column). It reads the trips
/// whose service runs on the date; a frequency trip counts as its
/// departures, one at the start of each of its periods and every headway
/// after it, before the period's end.
///
/// No rows for a network without public transport or a date without
/// service. [`RouteError::Invalid`] when `date` is not a calendar date
/// (see [`validate_date`](crate::validate_date)), when a band ends at or
/// before its start or two bands overlap, when the layover is negative,
/// and when a frequency trip has a headway that is not positive.
pub fn transit_supply(
    network: &Network,
    date: u32,
    params: &SupplyParams,
) -> Result<TransitSupply, RouteError> {
    crate::supply::transit_supply(&network.street, network.layer(), date, params)
}

/// The vehicles that run the trips of `date` (`yyyymmdd`), trip by trip:
/// the blocks of the feed (GTFS `block_id`) where the trips have them, and
/// otherwise the fewest vehicles that run the trips of each route when a
/// vehicle can only start a trip where it ended one (see
/// [`TransitVehicles`] for the rules). With them, the vehicles on a trip
/// along the day and, per route, the vehicles used, the peak, the hours on
/// trips and the hours standing between trips.
///
/// Empty tables for a network without public transport or a date without
/// service. [`RouteError::Invalid`] when `date` is not a calendar date,
/// when a parameter is out of range (see [`VehiclesParams`]) and when a
/// frequency trip has a headway that is not positive.
pub fn transit_vehicles(
    network: &Network,
    date: u32,
    params: &VehiclesParams,
) -> Result<TransitVehicles, RouteError> {
    crate::supply::transit_vehicles(network.layer(), date, params)
}

/// Load a table of demand on the public transport network: the
/// passengers each pattern carries between consecutive stops, the
/// boardings, alightings and transfers at each stop, totals per route, and
/// what became of the demand of each pair (see [`DemandAssignment`] for
/// the tables). `demand` holds `(origin, destination, trips)`: indices
/// into `origins` and `destinations` (points as `(lat, lon)` degrees) and
/// a number of trips that is not negative and may be fractional. A pair
/// may appear once; one with 0 trips is not routed.
///
/// With [`AssignMethod::Shortest`](crate::AssignMethod::Shortest), the
/// default, the trips of a pair are spread evenly over the departure minutes of the window
/// ([`AssignParams::time_window`]), and those of a minute all take the
/// fastest trip of that minute: the trip
/// [`expanded_travel_time_matrix`] reports for it on a network of
/// scheduled trips (of trips of equal time, the one that search keeps).
/// On a network with frequency-based trips there are no random draws: a
/// vehicle of such a trip is boarded at its expected time, 60 s after the
/// stop is reached and then half a headway (with `exact_times`, at its
/// next scheduled departure), as [`trip_options`](crate::trip_options)
/// boards it. The trips of a minute whose fastest trip rides no vehicle
/// (the access mode all the way, which also wins when a trip by public
/// transport takes as long) are counted as
/// [`direct`](crate::AssignedPairs::direct) and load nothing; those of a minute
/// without a trip within the limits are
/// [`unassigned`](crate::AssignedPairs::unassigned).
///
/// It is not an equilibrium: vehicles have no capacity, travel times do
/// not change with the loads, and two lines share the demand of a pair
/// only as far as each is the fastest at some departure minute.
///
/// With [`AssignMethod::FrequencyShare`](crate::AssignMethod::FrequencyShare)
/// the service of the window is read as lines with frequencies and a
/// traveller follows the strategy of least expected time to the
/// destination (Spiess and Florian, 1989,
/// <https://doi.org/10.1016/0191-2615(89)90034-9>):
///
/// - each pattern of the [`AssignParams::transit_modes`] with trips that
///   leave their first stop in `[departure_time, departure_time +
///   time_window)` is a line. Its frequency is the number of those trips
///   over the seconds of the window, and its times between stops (rides
///   and stands at stops) are their means. A trip of `frequencies.txt`
///   counts, for each of its periods, the seconds of the period inside the
///   window over its headway, and weighs as much in the means;
/// - a traveller who has to board at a stop takes the first vehicle of a
///   set of attractive lines. With `f` the frequency of each line of the
///   set, `F` their sum and `x` the expected time of each from its
///   departure from the stop, the expected time from the stop is `60 s +
///   wait_factor / F + sum(f x) / F`, and the set is the one that makes it
///   least: the lines taken from the least `x` on while `x` (plus the
///   60 s) is below the expected time of those before. The passengers at
///   the stop board each line of the set in the proportion `f / F`;
/// - on board, a traveller stays or alights at each stop, whichever has
///   the least expected time; after alighting, the egress mode to the
///   destination, boarding again at the stop, or a walk to another stop to
///   board there, never two walks in a row: the walks and their limits are
///   those of the other method. From the origin, the access mode to the
///   stop of least expected time (of equal ones, the first in the order of
///   the network);
/// - at most [`AssignParams::max_rides`] vehicles are boarded: the
///   strategy is the best of those that never board more, and the
///   attractive lines of a stop depend on the rides left;
/// - a pair is [`direct`](crate::AssignedPairs::direct) when the access
///   mode all the way takes no longer than the expected time of its
///   strategy, and [`unassigned`](crate::AssignedPairs::unassigned) when
///   neither is within [`AssignParams::max_trip_duration`]. All its trips
///   have the same outcome, and the times and rides of
///   [`AssignedPairs`](crate::AssignedPairs) are expected values.
///
/// There is no capacity and no crowding in this method either. The times
/// of the departures within the window play no part in it, only their
/// number: a single line with evenly spaced departures is loaded as by the
/// other method, with a wait of 60 s plus half its headway.
///
/// Each origin is searched once for all its destinations (with
/// `FrequencyShare`, each destination is worked out once for all its
/// origins), on [`AssignParams::n_threads`] threads; the tables do not
/// depend on the number of threads.
///
/// [`RouteError::Invalid`] when the network has no public transport, the
/// parameters are invalid (with `FrequencyShare`, a `wait_factor` that is
/// not positive or more than 8 `max_rides`; with `Shortest`, a
/// `wait_factor` other than 0.5), an index of `demand` is out of range, a number
/// of trips is negative or not finite, or a pair appears twice;
/// [`RouteError::Cancelled`] when `params.cancel` is cancelled.
pub fn assign_demand(
    network: &Network,
    origins: &[(f64, f64)],
    destinations: &[(f64, f64)],
    demand: &[(u32, u32, f64)],
    params: &AssignParams,
) -> Result<DemandAssignment, RouteError> {
    let (layer, data) = network.transit_parts()?;
    crate::assign::assign_demand(
        &network.street,
        layer,
        data,
        origins,
        destinations,
        demand,
        params,
    )
}

/// The dates (`yyyymmdd`, ascending) on which some service of a trip in
/// the timetable runs: every day
/// of each such service's calendar on which it runs, and every date of its
/// calendar exceptions on which it runs. Services no trip uses do not
/// count; none for a network without public transport.
/// [`RouteError::Invalid`] when such a service's calendar has a start or
/// end that is not a date.
pub fn transit_service_dates(network: &Network) -> Result<Vec<u32>, RouteError> {
    match network.transit() {
        Some(layer) => crate::inspect::transit_service_dates(layer),
        None => Ok(Vec::new()),
    }
}

/// A starting fare structure for the network: one fare type per mode (`by =
/// "MODE"`), per agency id (`"AGENCY_ID"`, or `"AGENCY"`) or name
/// (`"AGENCY_NAME"`), or a single `GENERIC` type (anything else); every
/// route, type and transfer between two types costs `base_fare`, read as a
/// 32-bit float. The routes are in the network's route order (none
/// without public transport), the types and transfers in a fixed order
/// (that of a hash set of their names, not alphabetical).
pub fn setup_fare_structure(
    network: &Network,
    base_fare: f64,
    by: &str,
) -> Result<FareStructure, RouteError> {
    crate::fares::setup_fare_structure(network.layer(), base_fare, by)
}

/// A public transport scenario: a network derived from `network` by
/// applying `modifications` to it, one after the other (see
/// [`TransitModification`] and, for what each change does,
/// [`TransitChange`](crate::TransitChange)): changes to the timetable of
/// the trips each one selects, new stops, new routes and trips sent
/// another way. A later modification sees what the earlier ones did.
///
/// The result is a network like any other: every function takes it, it
/// can be saved and read back, and a scenario can be applied to it in
/// turn. `network` is not changed.
///
/// What the two hold in common depends on what the scenario does:
///
/// - With changes to the timetable alone (more or fewer trips, trips
///   removed, other speeds), they hold the same streets, stops and
///   walking tables in memory, and every trip pattern the scenario
///   leaves alone; only the patterns it changes are copied, so that a
///   scenario costs little time and memory, whatever the size of the
///   network.
/// - With new routes or trips sent another way, the scenario has, besides,
///   its own transfers between stops, found again as a build finds them
///   (the nearest stop of each pattern within 1 km on foot of each stop),
///   over the patterns that have trips. The streets and the walking
///   distances from the stops are still those of `network`.
/// - With new stops, the scenario has its own copy of the streets, to
///   which the new stops are linked, and its own walking tables: those
///   of the new stops, and those of the stops within 2 km on foot of a
///   new link, computed again.
///
/// Patterns keep their indices, stops and lines (one left without trips
/// stays, with no trips and so no `direction_id`), and new stops and
/// patterns come after the ones the network has: the tables of
/// [`transit_patterns`] and [`transit_supply`] of the two networks show
/// what changed, and [`transit_scenario_summary`] counts it per
/// modification.
///
/// The derived network gives the results of a network built from GTFS
/// feeds with the same changes written into them (the stops of
/// `stops.txt`, the trips of `trips.txt`, `stop_times.txt` and
/// `frequencies.txt` removed, added or re-timed, new stops in a feed
/// loaded last, after every other stop), except for what a build takes
/// from the order of the trips: there the pattern numbers follow the
/// `trip_id`s of the trips that are left, the routes are in the order of
/// their first trips, and a pattern is drawn along the shape of its
/// first trip. On a network with frequency-based trips, the departures
/// that [`transit_travel_time_matrix`] and the other functions with
/// random draws give each trip follow the order of the patterns, so that
/// two networks with the same timetable and other pattern numbers give
/// other draws of the same distribution.
///
/// [`RouteError::Invalid`] when the network has no public transport, and
/// when a modification cannot be applied, naming it by its position
/// (from 1) and saying why: no `route_id` given, an id that names no
/// route, pattern, trip or stop of the network, a selection that holds
/// no trip (and at which step it became empty), a factor that is not
/// positive and finite, a time of day that ends before it starts, a new
/// stop that cannot be linked to the streets, a new route whose id the
/// network has, a stretch without a way along the streets for a speed.
/// With no modifications the result is `network` again.
///
/// ```no_run
/// # fn main() -> Result<(), Box<dyn std::error::Error>> {
/// use peabiru_core::TransitModification;
/// let network = peabiru_core::build_from_dir("r/inst/extdata/spo", &Default::default())?;
/// // twice the departures of a rail line in the morning peak
/// let mut peak = TransitModification::scale_frequency(["CPTM L07"], 2.0);
/// peak.start = Some(6 * 3600);
/// peak.end = Some(9 * 3600);
/// let scenario = peabiru_core::apply_transit_scenario(&network, &[peak])?;
/// let summary = peabiru_core::transit_scenario_summary(&scenario);
/// println!("{} -> {} departures", summary.departures_before[0], summary.departures_after[0]);
/// # Ok(())
/// # }
/// ```
pub fn apply_transit_scenario(
    network: &Network,
    modifications: &[TransitModification],
) -> Result<Network, RouteError> {
    crate::transit_scenario::apply(network, modifications)
}

/// What each modification of the scenarios `network` was derived with
/// did (see [`TransitScenarioSummary`]): one row per modification, in
/// the order they were applied, along every [`apply_transit_scenario`]
/// that led to this network; no rows for a network as built. The summary
/// is saved with the network.
pub fn transit_scenario_summary(network: &Network) -> TransitScenarioSummary {
    network.scenario().clone()
}
