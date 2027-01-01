//! Multimodal routing engine behind the `peabiru` packages for R, Python and
//! JavaScript.
//!
//! The engine builds a routable [`Network`] in memory from an OpenStreetMap
//! PBF extract (walk, bike, car), optionally GTFS feeds (public transport)
//! and an elevation raster, and computes over it:
//!
//! - travel-time matrices by street ([`street_travel_time_matrix`]) and by
//!   public transport ([`transit_travel_time_matrix`]: any subset of the
//!   transit modes, reached and left on foot, by bicycle or by car), with
//!   percentiles and Monte Carlo draws for frequency-based feeds;
//! - accessibility with five decay functions ([`transit_accessibility`],
//!   [`street_accessibility`]);
//! - expanded and arrival-time matrices ([`expanded_travel_time_matrix`],
//!   [`arrival_travel_time_matrix`]);
//! - isochrones, as polygons or street segments (see [Isochrones](#isochrones));
//! - detailed itineraries, leg by leg ([`detailed_itineraries`]), and
//!   driving directions, maneuver by maneuver ([`driving_directions`]);
//! - map matching: the streets a line or a GPS trace follows by car
//!   ([`match_trace`]);
//! - fares: travel times within a budget, fares of itineraries and the
//!   Pareto frontier of time and fare (see [Fares](#fares));
//! - slope costs for walking and cycling from a GeoTIFF raster ([`Elevation`]);
//! - scenarios of car speeds and levels of traffic stress ([`Scenario`]);
//! - facility location on a table of travel times: maximal covering, set
//!   covering, p-median and p-center ([`locate_facilities`]), and the
//!   two-step floating catchment area ([`floating_catchment`]);
//! - what a network holds, and the GTFS errors of each feed (see
//!   [Inspecting a network](#inspecting-a-network)).
//!
//! A network that was built can be kept in a file and read back in a
//! fraction of the time of building it ([`Network::save`] and
//! [`Network::load`], or [`Network::to_bytes`] and [`Network::from_bytes`]).
//! One saved with [`Network::save_mappable`] can also be used from its file
//! without reading it whole ([`Network::open`]), for large networks and
//! devices with little memory; [`BuildOptions::car_only`] leaves out what a
//! car does not need.
//!
//! This crate is the shared core: the R package (extendr), the Python
//! package (PyO3) and the JavaScript package (wasm-bindgen) are thin
//! bindings over the same functions, so they all return the same numbers;
//! the `peabiru` command-line tool runs it on CSV files.
//!
//! # Example
//!
//! Build a network from a directory holding one OpenStreetMap `.pbf` and
//! the GTFS `.zip` feeds, then compute a street and a public transport
//! matrix between the same points:
//!
//! ```no_run
//! use peabiru_core::{
//!     build_from_dir, street_travel_time_matrix, transit_travel_time_matrix, BuildOptions,
//!     Mode, RouteParams, TransitParams,
//! };
//!
//! # fn main() -> Result<(), Box<dyn std::error::Error>> {
//! // the São Paulo sample of the repository (r/inst/extdata/spo)
//! let network = build_from_dir("r/inst/extdata/spo", &BuildOptions::default())?;
//! for w in network.build_warnings() {
//!     eprintln!("warning: {w}");
//! }
//! let points = [(-23.5563, -46.6290), (-23.5577, -46.6321)]; // (lat, lon)
//!
//! // walking, with the default parameters
//! let walk = street_travel_time_matrix(&network, &points, &points, Mode::Walk, &RouteParams::default())?;
//! println!("walk: {:?} min", walk.get(0, 1));
//!
//! // walking and public transport, Monday 2019-05-13 from 14:00
//! let mut params = TransitParams::default();
//! params.date = 20190513;
//! params.departure_time = 14 * 3600;
//! params.seed = Some(42);
//! let transit = transit_travel_time_matrix(&network, &points, &points, &params)?;
//! println!("transit: {:?} min at percentiles {:?}", transit.get(0, 1), transit.percentiles());
//! # Ok(())
//! # }
//! ```
//!
//! A [`Network`] is built once and shared by every call (and by threads):
//! every function takes it whole, so the streets and the public transport
//! layer linked to them always go together.
//!
//! [`build_from_bytes`] builds the same network from data held in memory
//! (the `.pbf` and the feeds' `.zip` files as bytes), for callers without
//! a file system, such as the JavaScript package on WebAssembly.
//!
//! # Threads
//!
//! Each parameter struct has an `n_threads` field: the work is shared out
//! among that many worker threads (0 = all cores), and the results never
//! depend on it. On WebAssembly targets, where `std` cannot start threads,
//! everything runs on the calling thread whatever `n_threads` says.
//!
//! # Parameters
//!
//! Every parameter struct ([`BuildOptions`], [`RouteParams`],
//! [`TransitParams`], [`AccessibilityParams`], [`ItineraryParams`],
//! [`DrivingParams`], [`SnapParams`], [`MatchParams`], [`LocationParams`],
//! [`FloatingCatchmentParams`]) starts from `Default`
//! ([`BuildOptions::elevation`] is off by default) and is filled in by
//! setting its public fields:
//!
//! ```
//! let mut p = peabiru_core::RouteParams::default();
//! p.walk_speed = 4.5;
//! p.max_trip_duration = 60;
//! ```
//!
//! The structs are `#[non_exhaustive]`, so later versions can add fields
//! without breaking this code; for the same reason they cannot be written
//! as struct expressions outside this crate, not even with
//! `..Default::default()`. Invalid values are rejected with
//! [`RouteError::Invalid`] before any routing.
//!
//! # Isochrones
//!
//! Polygon isochrones take two calls: a travel-time surface to the cells of
//! a Web Mercator grid ([`street_travel_time_surface`],
//! [`transit_travel_time_surface`]), then [`isochrone_polygons`] on it.
//! Line isochrones route a matrix to the centroids of [`street_edges`] and
//! band it with [`isochrone_lines`]. The functions say what they return and
//! what is left to the caller (repairing and clipping the polygons).
//!
//! # Inspecting a network
//!
//! What a network holds: where points snap to the streets
//! ([`find_snap`], and [`snap_to_street`] for a car, with the street it is
//! on), the box of the street network
//! ([`Network::street`], [`StreetNetwork::bbox`]), its vertices and edges ([`street_vertices`],
//! [`street_edges`]), the names, numbers and destinations of given edges
//! ([`street_edge_attributes`], on a network built with
//! [`BuildOptions::street_names`]), the transit stops and the routes of each trip
//! pattern ([`transit_stops`], [`transit_routes`]), the patterns and their
//! timetables as tables ([`transit_patterns`]), what the timetable offers
//! on a date per route and time band and the vehicles that run it
//! ([`transit_supply`], [`transit_vehicles`]), a table of demand loaded
//! on the routes ([`assign_demand`]), the dates with service
//! ([`transit_service_dates`], [`TransitLayer::n_services_active_on`]) and
//! the errors gtfs-lib reports loading a feed ([`gtfs_errors`]).
//!
//! A network is not built from a feed with GTFS errors of priority `HIGH`,
//! or from one gtfs-lib cannot load: the build fails, and
//! [`NetworkError::high_priority_gtfs_errors`] names the feeds. With
//! [`BuildOptions::ignore_gtfs_errors`] it is built from what can be read,
//! and [`Network::build_warnings`] says which feeds those are (with the
//! warnings about the elevation raster).
//!
//! # Itineraries
//!
//! [`detailed_itineraries`] routes each origin to the destination of the
//! same index and returns the trips leg by leg ([`Itinerary`],
//! [`ItineraryLeg`]), with their lines: by a street mode, or with public
//! transport the fastest trip over the departure window or, with
//! [`ItineraryParams::shortest_path`] `false`, the alternatives of the
//! multi-criteria router. Networks with frequency-based trips are refused
//! there. [`write_itineraries_csv`] writes them to CSV files.
//!
//! A ride names its stops, its trip and its trip pattern
//! ([`ItineraryLeg::trip_id`], [`ItineraryLeg::pattern`],
//! [`ItineraryLeg::board_stop_sequence`]), which join to the tables of
//! [`transit_patterns`]: the stops it passes and the times at each.
//!
//! # Driving directions
//!
//! [`driving_directions`] says what a driver is told along the car itinerary
//! of each pair: one [`Maneuver`] per turn, ramp, fork, roundabout or new
//! street name, with the street after it and the distance, the time and the
//! line to the next. It needs a network built with
//! [`BuildOptions::street_names`]. [`osrm_route`] writes the maneuvers of a
//! pair in JSON, as the steps of OSRM's route answer, for the programs that
//! read those. A trip can start in the direction the car is going
//! ([`DrivingParams::bearings`]), which [`snap_to_street`] shows on the
//! street.
//!
//! # Tolls, ferries and the surface of the streets
//!
//! A network built with [`BuildOptions::road_features`] knows which streets
//! have a toll or are unpaved, and has the ferries that take cars. The car
//! trips of [`driving_directions`] and [`detailed_itineraries`] can then
//! keep off any of these ([`DrivingParams::avoid`],
//! [`ItineraryParams::avoid`]), and say how many metres of each they have and
//! what could not be avoided ([`RoadFeature`]). With
//! [`BuildOptions::surface_speeds`] cars are slower on streets with a bad
//! surface, in every function ([`SurfaceSpeeds`]). Both are off unless asked
//! for. [`street_edge_attributes`] gives what such a network knows of each
//! street edge: its surface, and whether it has a toll, is a ferry or is
//! unpaved.
//!
//! # Map matching
//!
//! [`match_trace`] finds the streets that lines or the points of GPS traces
//! follow by car: the way driven, with its street edges, length and time,
//! the place of each point on it and, on a network with street names, the
//! directions along it. Where a trace is on no street it is kept as it came.
//! [`read_traces`] reads traces from GPX, KML and GeoJSON files, and
//! [`osrm_match`] writes a matched trace in JSON, in the shape of OSRM's
//! match answer.
//!
//! # Fares
//!
//! A [`FareStructure`] ([`setup_fare_structure`], [`read_fare_structure`],
//! [`write_fare_structure`]) in [`TransitParams::fare_structure`] routes
//! public transport with the multi-criteria router and fares; with
//! [`TransitParams::max_fare`] the matrices and accessibility keep the
//! fastest trip within the budget. [`pareto_frontier`] gives, per
//! destination, the travel time at each fare cutoff where it changes, and
//! [`ItineraryParams::fare_structure`] the fares of itineraries.
//!
//! # Elevation
//!
//! With [`BuildOptions::elevation`] set to [`Elevation::Tobler`] or
//! [`Elevation::Minetti`], walking and cycling times depend on the slope of
//! each street, from the `.tif` raster of the directory
//! ([`build_from_dir`]) or from its bytes
//! ([`build_from_bytes_with_elevation`], which lists the rasters and
//! coordinate systems supported). [`StreetNetwork::elevation_warnings`]
//! reports voids, out-of-range values and samples on a pixel boundary.
//!
//! # Results
//!
//! A matrix is returned in a type of its own ([`StreetMatrix`],
//! [`TransitMatrix`], [`ExpandedMatrix`], [`Accessibility`]), which gives
//! its dimensions, single values, rows, and its whole buffer without
//! copying (`into_vec`, `into_values`). [`CsvOutput`] writes them to one
//! CSV file per origin, formatted as `data.table::fwrite` formats them.
//!
//! # Scenarios
//!
//! [`RouteParams::scenario`], [`TransitParams::scenario`] and
//! [`ItineraryParams::scenario`] change the car speeds and the levels of
//! traffic stress of the streets for one call (see [`Scenario`]); the
//! network itself is left as it is.
//!
//! # Facility location
//!
//! [`locate_facilities`] chooses where to open facilities, by one of four
//! models ([`LocationModel`]), and [`floating_catchment`] compares supply
//! with demand around each place. Both work on a [`CostTable`], the minutes
//! from each demand point to each site, whatever computed it:
//! [`CostTable::from_minutes`] takes the minutes of a matrix of this crate.
//! The models are solved by heuristics (greedy construction, then vertex
//! substitution), deterministically and with no dependency.
//!
//! # Cancellation
//!
//! Every routing parameter struct holds a [`CancelToken`]: cancel a clone
//! of it from another thread and the computation returns
//! [`RouteError::Cancelled`].
//!
//! # Routing model and credits
//!
//! The routing model follows that of Conveyal's
//! [R5](https://github.com/conveyal/r5) (MIT), from which the routing logic
//! is ported; the repository checks the results against reference outputs
//! (see the [comparison with r5r](https://strategicprojects.github.io/peabiru-routing/rust/parity.html)).
//! The few places where results depend on the platform
//! (the order in which the operating system lists GTFS feeds, the C++
//! library isoband was built with) are documented with the functions
//! concerned.
//!
//! Polygon isochrones are a translation of the isoband algorithm (MIT);
//! parts of Apache Commons Math 3.0 (Apache-2.0) and fdlibm 5.3 are
//! translated, so that the numbers are the same on every platform. The
//! notices of these and of
//! the other works the crate derives from are in `LICENSE-THIRD-PARTY`.

#![warn(missing_docs)]

mod assign;
mod cancel;
mod elevation;
mod error;
mod fares;
mod fastmath;
mod fastmath_trig;
mod fdlibm;
mod flat;
mod gdal;
mod gtfs;
mod guidance;
mod inspect;
mod isochrone;
mod itinerary;
mod jcompat;
mod location;
mod matching;
mod network;
mod options;
mod osm;
mod output;
mod patterns;
mod saved;
mod shared;
mod street;
mod supply;
mod sys;
mod transit;
mod transit_scenario;

#[cfg(test)]
mod review_tests;
#[cfg(test)]
mod sample_data;

pub use assign::{
    AssignMethod, AssignParams, AssignedPairs, AssignedRoutes, AssignedSegments, AssignedStops,
    AssignedTrips, CapacityRule, DemandAssignment, VehicleCapacity,
};
pub use cancel::{CancelToken, RouteError};
pub use elevation::Elevation;
pub use error::NetworkError;
pub use fares::{
    read_fare_structure, write_fare_structure, FarePerRoute, FarePerTransfer, FarePerType,
    FareStructure,
};
pub use gtfs::validate::{gtfs_errors, GtfsErrorPriority, GtfsFeedError};
pub use guidance::osrm::{DrivingSide, OsrmGeometry, OsrmParams};
pub use guidance::{DrivingParams, Maneuver, ManeuverJunction, ManeuverModifier, ManeuverType};
pub use inspect::{
    Snap, SnapParams, StreetEdgeAttributes, StreetPosition, StreetVertices, TransitRoutes,
    TransitStops,
};
pub use isochrone::{
    isochrone_cutoffs, isochrone_lines, isochrone_polygons, isochrone_trip_limit, IsochroneLine,
    IsochronePolygon, Polygon, StreetEdges, TravelTimeSurface, WebMercatorGrid,
};
pub use itinerary::{
    write_itineraries_csv, write_itineraries_csv_with, Itinerary, ItineraryColumns, ItineraryLeg,
    ItineraryNotes, ItineraryParams,
};
pub use location::{
    allocate_budget, allocate_budget_with, distance_pairs, floating_catchment, locate_facilities,
    BudgetAllocation, BudgetCriterion, BudgetGroup, BudgetRules, CostTable, DistancePairs,
    FloatingCatchment, FloatingCatchmentParams, LocationModel, LocationParams, LocationSolution,
};
pub use matching::files::{read_traces, traces_from_bytes};
pub use matching::{MatchParams, MatchedPoint, MatchedStretch, MatchedTrace, Trace};
pub use network::assign_demand;
pub use network::{
    apply_transit_scenario, arrival_travel_time_matrix, build_from_bytes,
    build_from_bytes_with_elevation, build_from_dir, build_network, detailed_itineraries,
    detailed_itineraries_noted, driving_directions, expanded_travel_time_matrix, find_snap,
    match_trace, osrm_match, osrm_route, pareto_frontier, setup_fare_structure, snap_to_street,
    street_accessibility, street_edge_attributes, street_edges, street_travel_time_matrix,
    street_travel_time_surface, street_vertices, transit_accessibility, transit_patterns,
    transit_routes, transit_scenario_summary, transit_service_dates, transit_stops, transit_supply,
    transit_travel_time_matrix, transit_travel_time_surface, transit_vehicles, Network,
};
pub use options::{
    trip_options, write_trip_options_csv, write_trip_options_csv_with, Criterion, TripOption,
    TripOptionsParams,
};
pub use output::CsvOutput;
pub use patterns::{
    PatternFrequencies, PatternRows, PatternStopTimes, PatternStops, PatternTrips, TransitPatterns,
};
pub use saved::cache::{build_from_dir_cached, CacheParams, CachedNetwork, NETWORK_CACHE_FILE};
pub use street::{
    Bearing, BuildOptions, CarSpeeds, LtsChange, LtsLine, Mode, RoadFeature, RouteParams, Scenario,
    SpeedPolygon, StreetEngine, StreetMatrix, StreetNetwork, SurfaceSpeeds, UntaggedStreets,
};
pub use supply::{
    SupplyBy, SupplyParams, TransitSupply, TransitVehicles, VehicleBlocks, VehiclesInService,
    VehiclesParams, VehiclesSummary,
};
pub use transit::accessibility::{
    accessibility_trip_limits, Accessibility, AccessibilityParams, Destinations,
};
pub use transit::decay::DecayFunction;
pub use transit::expanded::{arrival_departure, Breakdown, ExpandedMatrix, ExpandedRow};
pub use transit::layer::{gtfs_files_in_dir, DroppedTrips, FeedReport, TransitLayer};
pub use transit::matrix::{validate_date, validate_percentiles, TransitMatrix, TransitParams};
pub use transit::pareto::{ParetoFrontier, ParetoRow};
pub use transit::raptor::TransitMode;
pub use transit_scenario::{
    HeadwayPeriod, NewStop, StretchTimes, TransitChange, TransitModification,
    TransitScenarioSummary,
};

/// Version of this crate, as published.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Internals for this repository's own tools (the `peabiru` command-line
/// tool), **not part of the API**: anything here may change or go away in
/// any release, semantic versioning does not apply, and the items are left
/// out of the documentation on purpose. Do not use them from other crates.
#[doc(hidden)]
pub mod unstable {
    pub use crate::fares::zipio::{fwrite_csv, fwrite_csv_native, zip_deflated, FwriteColumn};
    pub use crate::gdal::{gdal_geojson_coordinate, gdal_geojson_text};

    /// The check [`CsvOutput::new`](crate::CsvOutput::new) and the writers
    /// of pairs make on the ids their file names are built from, for the
    /// packages to make before routing.
    pub fn check_output_ids<'a>(
        ids: impl IntoIterator<Item = &'a str>,
    ) -> Result<(), crate::RouteError> {
        crate::output::check_file_ids(ids)
    }

    /// The files of [`write_fare_structure`](crate::write_fare_structure)'s
    /// archive, by name, with the platform's line ends.
    pub fn fare_structure_files(
        s: &crate::FareStructure,
    ) -> Result<Vec<(&'static str, String)>, crate::RouteError> {
        let csvs = crate::fares::zipio::fare_csvs(s, crate::output::LINE_END)?;
        Ok(crate::fares::zipio::FILES
            .iter()
            .copied()
            .zip(csvs)
            .collect())
    }

    /// Traces from the lines of a file read elsewhere: the name and the
    /// lines, `(lat, lon)`, of each of its tracks or features, with the ids
    /// [`read_traces`](crate::read_traces) would give them.
    #[allow(clippy::type_complexity)]
    pub fn traces_with_ids(
        groups: Vec<(Option<String>, Vec<Vec<(f64, f64)>>)>,
    ) -> Result<Vec<crate::Trace>, crate::RouteError> {
        let group = |(name, lines)| crate::matching::files::Group { name, lines };
        crate::matching::files::with_ids(groups.into_iter().map(group).collect())
            .map_err(|e| crate::RouteError::Invalid(format!("'trace': {e}")))
    }

    /// [`read_traces`](crate::read_traces), which here takes `.csv` files of
    /// points too, and, for whoever called, a warning if geometries of the
    /// file are left out.
    pub fn read_traces_with_note(
        path: impl AsRef<std::path::Path>,
    ) -> Result<(Vec<crate::Trace>, Option<String>), crate::RouteError> {
        crate::matching::files::read_points_too(path.as_ref())
    }

    /// [`traces_from_bytes`](crate::traces_from_bytes) with the warning of
    /// [`read_traces_with_note`].
    pub fn traces_from_bytes_with_note(
        name: &str,
        bytes: &[u8],
    ) -> Result<(Vec<crate::Trace>, Option<String>), crate::RouteError> {
        crate::matching::files::from_bytes_with_note(name, bytes)
    }
    pub use crate::isochrone::CxxLibrary;
    pub use crate::transit_scenario::ModificationFields;

    /// Part `part` of `parts` (from 0) of
    /// [`assign_demand`](crate::assign_demand): the loads of a contiguous
    /// share of the origins (method shortest) or of the destinations
    /// (method frequency_share), as bytes for [`assign_demand_merge`], for
    /// the packages whose workers each hold a copy of the network.
    #[allow(clippy::too_many_arguments)]
    pub fn assign_demand_part(
        network: &crate::Network,
        origins: &[(f64, f64)],
        destinations: &[(f64, f64)],
        demand: &[(u32, u32, f64)],
        params: &crate::AssignParams,
        part: usize,
        parts: usize,
    ) -> Result<Vec<u8>, crate::RouteError> {
        let (layer, data) = network.transit_parts()?;
        crate::assign::assign_demand_part(
            network.street(),
            layer,
            data,
            origins,
            destinations,
            demand,
            params,
            part,
            parts,
        )
    }

    /// The tables of [`assign_demand`](crate::assign_demand) from all the
    /// parts of [`assign_demand_part`], in order, worked out with the same
    /// arguments: the same tables, to the last bit, as a call in one piece.
    pub fn assign_demand_merge(
        network: &crate::Network,
        origins: &[(f64, f64)],
        destinations: &[(f64, f64)],
        demand: &[(u32, u32, f64)],
        params: &crate::AssignParams,
        parts: &[&[u8]],
    ) -> Result<crate::DemandAssignment, crate::RouteError> {
        let (layer, _) = network.transit_parts()?;
        crate::assign::assign_demand_merge(
            network.street(),
            layer,
            origins,
            destinations,
            demand,
            params,
            parts,
        )
    }
    /// [`isochrone_polygons`](crate::isochrone_polygons) with the rings in
    /// the order isoband gives them when built with `lib`, whatever the
    /// platform (for comparing results across platforms).
    pub fn isochrone_polygons_in(
        surface: &crate::TravelTimeSurface,
        cutoffs: &[f64],
        lib: CxxLibrary,
    ) -> Result<Vec<crate::IsochronePolygon>, crate::RouteError> {
        crate::isochrone::isochrone_polygons_in(surface, cutoffs, lib)
    }
    pub use crate::osm::pbf::{read_pbf_file, tag, Extract, ReadOptions};
    pub use crate::street::scenario::{java_parse_float, java_parse_int, java_parse_long};

    /// The street edges of the network the street searches of a call with
    /// scenario `s` run on (`None`: the scenario changes nothing).
    pub fn scenario_street_edges(
        network: &crate::Network,
        s: &crate::Scenario,
    ) -> Result<Option<crate::StreetEdges>, crate::RouteError> {
        Ok(s.apply(network.street())?
            .map(|net| crate::isochrone::street_edges(&net)))
    }
    /// Where a point meets the streets by bicycle and how a bicycle travels
    /// the two parts of that edge, for the comparison with R5's times in
    /// the repository's tools (`bench/compare`). See [`bicycle_ends`].
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct BicycleEnd {
        /// The street pair the point links to (its forward edge is twice
        /// this number).
        pub pair: u32,
        /// Millimetres along the edge from its first vertex to the split,
        /// and from the split to its second vertex.
        pub distance0_mm: i32,
        pub distance1_mm: i32,
        /// Millimetres from the point to the split, walked.
        pub off_street_mm: i32,
        /// How a bicycle travels the forward edge (from the first vertex
        /// toward the second) and the backward edge: `'B'` ridden, `'W'`
        /// walked, `'N'` neither allowed (ridden at the ends of a trip).
        pub forward: char,
        pub backward: char,
        /// Seconds a trip from this point can take beyond R5's time, which
        /// rides both parts: the larger, over the two parts, of the walk of
        /// that part less its ride, as the start of a search rounds them
        /// (0 when no part is walked).
        pub origin_extra_s: i32,
        /// The same for a trip to this point, as the end of a search rounds
        /// the parts (`mm / speed_mm_s`).
        pub destination_extra_s: i32,
    }

    /// [`BicycleEnd`] of each point (`None` where it cannot be linked by
    /// bicycle), with the request's speeds (km/h), highest level of
    /// traffic stress and street scenario (whose levels of traffic stress
    /// decide). Not for users: it serves the comparison tools of the
    /// repository, and may change or go at any version.
    pub fn bicycle_ends(
        network: &crate::Network,
        points: &[(f64, f64)],
        walk_speed: f64,
        bike_speed: f64,
        max_lts: i32,
        scenario: &crate::Scenario,
    ) -> Result<Vec<Option<BicycleEnd>>, crate::RouteError> {
        use crate::street::router::{bicycle_end_mode, bicycle_mode_on};
        network.has_streets_for(crate::Mode::Bicycle)?;
        use crate::street::Mode;
        crate::RouteParams {
            walk_speed,
            bike_speed,
            max_lts,
            ..crate::RouteParams::default()
        }
        .validate()?;
        let base = network.street();
        let scen = scenario.apply(base)?;
        let net = scen.as_ref().unwrap_or(base);
        let walk = (walk_speed * 5.0 / 18.0) as f32;
        let bike = (bike_speed * 5.0 / 18.0) as f32;
        let (walk_mms, bike_mms) = ((walk * 1000.0f32) as i32, (bike * 1000.0f32) as i32);
        let walked = |e: usize| bicycle_end_mode(net.edge_flags[e], max_lts) == Mode::Walk;
        let code = |e: usize| match bicycle_mode_on(net.edge_flags[e], max_lts) {
            Some(Mode::Bicycle) => 'B',
            Some(_) => 'W',
            None => 'N',
        };
        let mut scratch = Vec::new();
        Ok(points
            .iter()
            .map(|&(lat, lon)| {
                let s =
                    crate::street::link::find_split(net, lat, lon, Mode::Bicycle, &mut scratch)?;
                let fwd = s.edge as usize;
                let start =
                    |d: i32| ((d / 1000) as f32 / walk) as i32 - ((d / 1000) as f32 / bike) as i32;
                let end = |d: i32| d / walk_mms - d / bike_mms;
                // the origin's part toward its first vertex is the backward
                // edge's; a destination is reached from its first vertex by
                // the forward edge
                let part = |e: usize, extra: i32| if walked(e) { extra } else { 0 };
                Some(BicycleEnd {
                    pair: s.edge / 2,
                    distance0_mm: s.distance0_mm,
                    distance1_mm: s.distance1_mm,
                    off_street_mm: s.distance_to_edge_mm,
                    forward: code(fwd),
                    backward: code(fwd + 1),
                    origin_extra_s: part(fwd + 1, start(s.distance0_mm))
                        .max(part(fwd, start(s.distance1_mm))),
                    destination_extra_s: part(fwd, end(s.distance0_mm))
                        .max(part(fwd + 1, end(s.distance1_mm))),
                })
            })
            .collect())
    }

    /// What [`make_car_hierarchy`] made.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct CarHierarchyMade {
        /// Places a car can be at: a directed edge, and where it is in the
        /// turn restrictions with via ways; and those of them that are for
        /// these restrictions alone.
        pub nodes: usize,
        pub restriction_nodes: usize,
        /// Turns from one to another.
        pub arcs: usize,
        /// Shortcuts added, arcs kept of both, and rounds.
        pub shortcuts: usize,
        pub kept: usize,
        pub rounds: usize,
    }

    /// Give a network the hierarchy of its car trips, as
    /// [`BuildOptions::car_hierarchy`](crate::BuildOptions::car_hierarchy)
    /// does when it is built: the same one. `progress(done, all)` is told
    /// how many of the nodes are done, now and then. `None`, and the
    /// network as it was, when `cancel` is cancelled.
    pub fn make_car_hierarchy(
        network: &mut crate::Network,
        n_threads: usize,
        cancel: &crate::CancelToken,
        progress: impl FnMut(usize, usize),
    ) -> Option<CarHierarchyMade> {
        let m = network.make_car_hierarchy(n_threads, cancel, progress)?;
        Some(CarHierarchyMade {
            nodes: m.nodes,
            restriction_nodes: m.extra_nodes,
            arcs: m.arcs,
            shortcuts: m.shortcuts,
            kept: m.kept,
            rounds: m.rounds,
        })
    }

    /// What a saved network holds, as its headers say.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct SavedNetwork {
        pub format: u32,
        /// The version of peabiru-core that wrote it.
        pub version: String,
        /// Whether it was built with
        /// [`BuildOptions::car_only`](crate::BuildOptions::car_only).
        pub car_only: bool,
        pub sections: Vec<SavedSection>,
    }

    /// A section of a saved network.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct SavedSection {
        /// Its four letters, and what it holds.
        pub tag: String,
        pub what: &'static str,
        /// Its size with its header: with the 64 bytes at the start, these
        /// are all of the file.
        pub bytes: u64,
    }

    /// The sections of a file that [`Network::save`](crate::Network::save)
    /// or [`Network::save_mappable`](crate::Network::save_mappable) wrote,
    /// reading none of them.
    pub fn saved_sections(
        path: impl AsRef<std::path::Path>,
    ) -> Result<SavedNetwork, crate::NetworkError> {
        crate::saved::contents(path.as_ref())
    }

    /// Whether the arcs of the network's car hierarchy are steps that the
    /// streets have, in their seconds, which reading a network does not
    /// check.
    pub fn check_car_hierarchy(net: &StreetNetwork) -> Result<(), String> {
        let h = net.car_hierarchy.as_ref();
        h.ok_or("the network has no car hierarchy")?
            .check_steps(net)
    }

    /// The first directed edge of every turn restriction with via ways.
    pub fn via_way_restrictions(net: &StreetNetwork) -> Vec<u32> {
        let with_via = net.restrictions.iter().filter(|r| !r.via_edges.is_empty());
        with_via.map(|r| r.from_edge).collect()
    }

    /// Two points linked to the streets for a car trip, to be found by
    /// each of the two ways there are, for the comparison of the two in the
    /// repository's tools.
    #[derive(Debug, Clone, Copy)]
    pub struct CarPair(crate::street::link::Split, crate::street::link::Split);

    /// A car trip as one of the two ways found it.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct CarPairTrip {
        /// Seconds from the origin to the place on the destination's
        /// street, and millimetres.
        pub seconds: i32,
        pub distance_mm: i32,
        /// The directed edges travelled to their ends, the start's first,
        /// and the one the destination is on.
        pub edges: Vec<u32>,
    }

    impl CarPair {
        /// `None` when a point cannot be linked by car.
        pub fn link(
            net: &StreetNetwork,
            origin: (f64, f64),
            destination: (f64, f64),
        ) -> Option<Self> {
            use crate::street::{link::find_split, Mode::Car};
            let mut s = Vec::new();
            Some(CarPair(
                find_split(net, origin.0, origin.1, Car, &mut s)?,
                find_split(net, destination.0, destination.1, Car, &mut s)?,
            ))
        }

        /// The two directed edges of the street the trip starts on, for
        /// `heading` in [`CarPair::trip`].
        pub fn start_edges(&self) -> [u32; 2] {
            [self.0.edge, self.0.edge + 1]
        }

        /// The fastest trip below `limit` seconds (0: any), and the nodes
        /// looked at, by the network's car hierarchy (`Err` when it has
        /// none) or by the search. With `heading`, one of
        /// [`CarPair::start_edges`], the car is on that edge and goes on
        /// along it.
        pub fn trip(
            &self,
            net: &StreetNetwork,
            hierarchy: bool,
            heading: Option<u32>,
            limit: i32,
        ) -> Result<(Option<CarPairTrip>, u64), String> {
            use crate::street::car_hierarchy as ch;
            use crate::street::p2p::{Req, Router};
            let CarPair(o, d) = self;
            let req = Req::new(3.6, 12.0, 2);
            let mut r = Router::new(net, crate::Mode::Car, req, false);
            r.time_limit = limit;
            r.set_origin_heading(*o, heading);
            let starts = r.starts();
            let (last, settled) = if hierarchy {
                let h = net.car_hierarchy.as_ref();
                let h = h.ok_or("the network has no car hierarchy")?;
                let mut s = ch::Scratch::new();
                let trip = h.trip(net, &starts, (d, [false; 2]), limit, 0, &mut s);
                let last = match &trip {
                    None => None,
                    Some(t) => Some(r.drive(t, d).ok_or("a trip that no car may make")?),
                };
                (last, s.settled)
            } else {
                r.set_destination(*d);
                r.route();
                (r.final_state(d), r.settled)
            };
            let trip = last.map(|last| {
                let path = r.path(last);
                let edge = |&i: &u32| r.states[i as usize].back_edge as u32;
                let edges: Vec<u32> = path.iter().map(edge).collect();
                let s = &r.states[last as usize];
                CarPairTrip {
                    seconds: s.dur,
                    distance_mm: s.dist,
                    edges,
                }
            });
            Ok((trip, settled))
        }

        /// The seconds of a trip of this pair worked out from its edges
        /// alone, apart from both; `None` when they are not a trip a car
        /// may make.
        pub fn worked_out(&self, net: &StreetNetwork, trip: &CarPairTrip) -> Option<i32> {
            use crate::street::car_hierarchy::{check::cost, Trip};
            use crate::street::p2p::{Req, Router};
            let (&onto, edges) = trip.edges.split_last()?;
            let req = Req::new(3.6, 12.0, 2);
            let mut r = Router::new(net, crate::Mode::Car, req, false);
            r.set_origin_split(self.0);
            let start = r.starts().into_iter().find(|x| x.0 == edges[0])?;
            let trip = Trip {
                secs: trip.seconds,
                edges: edges.to_vec(),
                onto,
            };
            cost(net, &trip, start, &self.1, [false; 2])
        }
    }

    pub use crate::street::flags;
    pub use crate::street::labels::{cms_to_ms, lts_of};
    use crate::StreetNetwork;

    /// One directed edge of a street network, as stored.
    #[derive(Debug, Clone, Copy)]
    pub struct Edge {
        /// OSM way id (negative for a generated connector).
        pub way: i64,
        /// Length in millimetres.
        pub length_mm: i32,
        /// Bit set of [`flags`].
        pub flags: u32,
        /// Car speed in cm/s, as stored.
        pub speed_cms: i16,
        /// Start and end vertex as `(lat, lon)`, fixed-point 1e-7 degrees.
        pub from: (i32, i32),
        pub to: (i32, i32),
    }

    /// The elevations R5 would sample on `net` from a GeoTIFF raster, in
    /// decimetres: one per vertex, and per edge pair the points every
    /// 10 m inside it (for comparing with R5's `ElevationCostField`).
    pub fn elevation_samples(
        net: &StreetNetwork,
        raster: &[u8],
    ) -> Result<(Vec<i16>, Vec<Vec<i16>>), String> {
        crate::elevation::samples_of(net, raster).map(|s| (s.vertex_dm, s.profile_dm))
    }

    /// A sample of [`raster_samples`]: the value read and whether the point
    /// is ambiguous (within nanometres of a pixel boundary, where R5's
    /// pixel depends on the machine), or why R5 fails there.
    pub type RasterSample = Result<(f64, bool), String>;

    /// R5's `RasterDataSourceSampler.readElevation` on a GeoTIFF raster, for
    /// each `(lon, lat)`: the value of the nearest pixel, 0 outside the
    /// raster (as Java's StrictMath places the point), or why R5 (or this
    /// reader) fails there. An error for a raster that cannot be read.
    pub fn raster_samples(
        raster: &[u8],
        points: &[(f64, f64)],
    ) -> Result<Vec<RasterSample>, String> {
        crate::elevation::read_points(raster, points)
    }

    /// The transform R5 (GeoTools) applies to WGS 84 `(lon, lat)` points
    /// for a raster in EPSG `code`, `None` for a system peabiru does not
    /// support (for comparing with GeoTools).
    pub fn crs_transform(code: u32, points: &[(f64, f64)]) -> Option<Vec<(f64, f64)>> {
        let c = crate::elevation::crs::lookup(code)?;
        Some(points.iter().map(|&(lon, lat)| c.apply(lon, lat)).collect())
    }

    /// The slope factor of directed edge `e` (`None` without elevation).
    pub fn edge_slope(net: &StreetNetwork, e: usize) -> Option<f32> {
        net.edge_slope.get(e).copied()
    }

    /// Directed edge `e` of `net` (`0..net.n_edges()`).
    pub fn edge(net: &StreetNetwork, e: usize) -> Edge {
        let (v0, v1) = (net.edge_from(e), net.edge_to(e));
        Edge {
            way: net.pair_way[e / 2],
            length_mm: net.pair_length_mm[e / 2],
            flags: net.edge_flags[e],
            speed_cms: net.edge_speed_cms[e],
            from: (net.v_lat[v0], net.v_lon[v0]),
            to: (net.v_lat[v1], net.v_lon[v1]),
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn version_is_set() {
        assert!(!super::VERSION.is_empty());
    }
}
