//! The command line: commands, options and their help.
//!
//! The options take the names of the arguments of the R and Python
//! packages' functions in kebab-case (`max_walk_time` is `--max-walk-time`)
//! and the same defaults; their values are checked as the packages check
//! them, before any routing.

use clap::{Args, Parser, Subcommand, ValueEnum};
use std::path::PathBuf;

const AFTER_HELP: &str = "\
Networks: a directory with one OpenStreetMap .pbf file, any number of GTFS
.zip feeds and an optional .tif elevation raster, or a .pbf file with --gtfs and --tif.
Points: CSV files with a header and the columns id, lon and lat (WGS 84).
Results: CSV (or GeoJSON) on standard output or in --output; progress and
warnings on standard error.

Exit status: 0 done, 1 a file or network that cannot be read or written, 2 a
bad argument, 130 interrupted (Ctrl-C).

Run `peabiru <command> --help` for a command's options and an example.";

/// peabiru: multimodal routing on OpenStreetMap and GTFS, from the shell.
#[derive(Parser)]
#[command(
    name = "peabiru",
    bin_name = "peabiru",
    version,
    about = "Multimodal routing on OpenStreetMap and GTFS: travel-time matrices, accessibility, \
             isochrones, itineraries and fares",
    after_help = AFTER_HELP,
    disable_help_subcommand = true,
    max_term_width = 100
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Subcommand)]
pub enum Command {
    /// Build a network and describe it: size, feeds, elevation, warnings;
    /// its service dates, or the GTFS errors of its feeds
    #[command(visible_alias = "build", after_help = INFO_EXAMPLES)]
    Info(InfoArgs),
    /// Check a saved network whole: its checksum, every number in it and,
    /// if it has one, that the hierarchy of its car trips follows its
    /// streets. A network saved with --mappable is not checked when it is
    /// used: check it once after copying or downloading it. This finds damage;
    /// it cannot tell a file made up on purpose, whose results may be wrong.
    /// Whoever distributes network files should publish a cryptographic hash
    /// of them (such as SHA-256) or sign them
    #[command(after_help = VERIFY_EXAMPLES)]
    Verify(VerifyArgs),
    /// Travel-time matrix between origins and destinations, by a street
    /// mode or by public transport (travel_time_matrix())
    #[command(after_help = MATRIX_EXAMPLES)]
    Matrix(MatrixArgs),
    /// Every trip of a public transport matrix, by departure minute and
    /// Monte Carlo draw (expanded_travel_time_matrix())
    #[command(after_help = EXPANDED_EXAMPLES)]
    Expanded(ExpandedArgs),
    /// The latest departure arriving by a given time, per pair
    /// (arrival_travel_time_matrix())
    #[command(after_help = ARRIVAL_EXAMPLES)]
    Arrival(ArrivalArgs),
    /// Opportunities reachable from each origin, cumulative or weighted by
    /// a decay function (accessibility())
    #[command(after_help = ACCESSIBILITY_EXAMPLES)]
    Accessibility(AccessibilityArgs),
    /// Areas (or street segments) reachable within each cutoff
    /// (isochrone())
    #[command(after_help = ISOCHRONE_EXAMPLES)]
    Isochrone(IsochroneArgs),
    /// Where to open new facilities: maximal covering, set covering,
    /// p-median or p-center on the travel times from the demand points to
    /// the candidate sites (locate_facilities())
    #[command(after_help = LOCATE_EXAMPLES)]
    Locate(LocateArgs),
    /// Supply against demand around each place: the two-step floating
    /// catchment area (floating_catchment())
    #[command(after_help = CATCHMENT_EXAMPLES)]
    Catchment(CatchmentArgs),
    /// Straight-line distances between two sets of points, up to a
    /// maximum distance; no network (distance_matrix())
    #[command(after_help = DISTANCE_EXAMPLES)]
    Distance(DistanceArgs),
    /// Share a budget of facilities among groups, from what each further
    /// facility adds in each group (allocate_budget())
    #[command(after_help = ALLOCATE_EXAMPLES)]
    Allocate(AllocateArgs),
    /// Trips leg by leg between pairs of points, with their lines
    /// (detailed_itineraries())
    #[command(after_help = ITINERARIES_EXAMPLES)]
    Itineraries(ItinerariesArgs),
    /// Driving directions between pairs of points: one row per maneuver of
    /// the fastest car trip, with its street, the metres and seconds driven
    /// to the next one, on a network with street names
    /// (driving_directions() of the Rust crate)
    #[command(after_help = DIRECTIONS_EXAMPLES)]
    Directions(DirectionsArgs),
    /// Map matching: the streets that lines or GPS traces (GPX, KML,
    /// GeoJSON or CSV) follow by car, as routes, point by point or as
    /// driving directions (match_trace() of the Rust crate)
    #[command(name = "match", after_help = MATCH_EXAMPLES)]
    Match(MatchArgs),
    /// Travel time against fare at each fare cutoff (pareto_frontier())
    #[command(after_help = PARETO_EXAMPLES)]
    Pareto(ParetoArgs),
    /// The trips not dominated on time, fare, transfers and walking
    /// (trip_options())
    #[command(after_help = OPTIONS_EXAMPLES)]
    Options(OptionsArgs),
    /// Where points snap to the street network (find_snap())
    #[command(after_help = SNAP_EXAMPLES)]
    Snap(SnapArgs),
    /// Export the street or transit network: edges, vertices, stops,
    /// routes or its bounding box (street_network_to_sf(),
    /// transit_network_to_sf(), street_network_bbox())
    #[command(after_help = NETWORK_EXAMPLES)]
    Network(NetworkExportArgs),
    /// The name, number, destination, class and length of given street
    /// edges, such as those of an itinerary, and on a network built with
    /// --road-features the surface of each and whether it has a toll, is a
    /// ferry or is unpaved (street_edge_attributes() of the Rust crate)
    #[command(after_help = STREET_EDGES_EXAMPLES)]
    StreetEdges(StreetEdgesArgs),
    /// The trip patterns and timetables of the network as tables: the
    /// patterns, the stops of each, the trips, their stop times or the
    /// periods of the frequency trips (transit_patterns())
    #[command(after_help = PATTERNS_EXAMPLES)]
    Patterns(PatternsArgs),
    /// What the timetable offers on a date, per route and time band:
    /// trips, headways, running times, distance, vehicle-hours and
    /// vehicle-km, cycle time and vehicles (transit_supply())
    #[command(after_help = SUPPLY_EXAMPLES)]
    Supply(SupplyArgs),
    /// The vehicles that run the trips of a date: the trips of each, the
    /// vehicles in service along the day, or the day of each route
    /// (transit_vehicles())
    #[command(after_help = VEHICLES_EXAMPLES)]
    Vehicles(VehiclesArgs),
    /// Load a table of demand on the public transport network: passengers
    /// per route segment, boardings and transfers per stop, totals per
    /// route, or what became of each pair (assign_demand())
    #[command(after_help = ASSIGN_EXAMPLES)]
    Assign(AssignArgs),
    /// Apply a public transport scenario (more or fewer trips, trips
    /// removed, trips faster or slower, new stops, new routes, trips sent
    /// another way) and write what each modification did; with
    /// --save-network, keep the scenario network
    /// (apply_transit_scenario(), transit_scenario_summary())
    #[command(after_help = SCENARIO_HELP)]
    Scenario(ScenarioCommandArgs),
    /// Fare structures: set one up for a network, read or check one
    #[command(subcommand)]
    Fares(FaresCommand),
    /// Shell completions for bash, zsh, fish, elvish or PowerShell
    #[command(
        after_help = "Example:\n  peabiru completions bash > ~/.local/share/bash-completion/completions/peabiru"
    )]
    Completions {
        /// The shell
        #[arg(value_enum)]
        shell: clap_complete::Shell,
    },
}

const INFO_EXAMPLES: &str = "\
Examples:
  peabiru info data/poa
  peabiru build data/poa --save-network poa.network
  peabiru info poa.network
  peabiru build brazil.osm.pbf --street-names --car-hierarchy --car-only \\
      --save-network brazil.network --mappable
  peabiru info brazil.network --sections
  peabiru info data/poa --service-dates -o dates.csv
  peabiru info data/poa --dates 2019-05-13,2019-05-18
  peabiru info data/poa --gtfs-errors -o errors.csv";
const VERIFY_EXAMPLES: &str = "\
Example:
  peabiru verify brazil.network";
const MATRIX_EXAMPLES: &str = "\
Examples:
  peabiru matrix data/poa --origins points.csv --mode WALK -o walk.csv
  peabiru matrix data/poa --origins points.csv --mode WALK,TRANSIT \\
      --departure 2019-05-13T14:00 --percentiles 25,50,75 -o ttm.csv";
const EXPANDED_EXAMPLES: &str = "\
Example:
  peabiru expanded data/poa --origins o.csv --destinations d.csv --mode WALK,BUS \\
      --departure 2019-05-13T14:00 --breakdown -o expanded.csv";
const ARRIVAL_EXAMPLES: &str = "\
Example:
  peabiru arrival data/poa --origins o.csv --destinations d.csv --mode WALK,TRANSIT \\
      --arrival 2019-05-13T15:00 -o arrival.csv";
const ACCESSIBILITY_EXAMPLES: &str = "\
Examples:
  peabiru accessibility data/poa --origins points.csv --opportunities jobs,schools \\
      --mode WALK,TRANSIT --departure 2019-05-13T14:00 --cutoffs 30,60 -o access.csv
  peabiru accessibility data/poa --origins points.csv --opportunities healthcare \\
      --mode BICYCLE --decay-function logistic --decay-value 5 --cutoffs 30";
const ISOCHRONE_EXAMPLES: &str = "\
Examples:
  peabiru isochrone data/poa --origins one.csv --departure 2019-05-13T14:00 \\
      --cutoffs 15,30,45 -o isochrones.geojson
  peabiru isochrone data/poa --origins one.csv --mode WALK --lines --cutoffs 10,20";
const LOCATE_EXAMPLES: &str = "\
Examples:
  peabiru locate data/spo --demand points.csv --demand-column population \\
      --candidates sites.csv --existing schools.csv --model max_cover \\
      --n-facilities 2 --cutoff 15 -o new-sites.csv
  peabiru locate data/spo --demand points.csv --candidates sites.csv \\
      --model p_median --n-facilities 3 --mode WALK,TRANSIT \\
      --departure 2019-05-13T14:00 --table demand";
const CATCHMENT_EXAMPLES: &str = "\
Example:
  peabiru catchment data/spo --demand points.csv --demand-column population \\
      --supply schools.csv --supply-column schools --cutoff 20 -o schools-per-resident.csv";
const DISTANCE_EXAMPLES: &str = "\
Examples:
  peabiru distance --origins homes.csv --destinations wells.csv --max-distance 1000 -o near.csv
  peabiru locate --travel-times near.csv --demand homes.csv --candidates wells.csv \\
      --n-facilities 5 --cutoff 1000";
const ALLOCATE_EXAMPLES: &str = "\
Curves: CSV with group and marginal (what each further facility of the group
adds, which may not increase), the rows of a group in the order of its
facilities, or ordered by the column order when there is one: the order and
marginal of the sites that `peabiru locate --model max_cover --no-swap` writes,
one run per group, with the group in a column.
Groups: CSV with group, total (its demand) and, optionally, covered (the demand
covered before any new facility), plus the columns named in --weights,
--tiers and --eligible.

Examples:
  peabiru allocate --curves curves.csv --budget 10 -o steps.csv
  peabiru allocate --curves curves.csv --groups groups.csv --budget 10 \\
      --criterion maximin --weights urgency --tiers tier --table groups";
const ITINERARIES_EXAMPLES: &str = "\
Example:
  peabiru itineraries data/poa --origins o.csv --destinations d.csv --mode WALK,TRANSIT \\
      --departure 2019-05-13T14:00 --format geojson -o trips.geojson";
const DIRECTIONS_EXAMPLES: &str = "\
Examples:
  peabiru directions data/poa --street-names --origins o.csv --destinations d.csv \\
      -o directions.csv
  peabiru build data/poa --street-names --save-network poa.network
  peabiru directions poa.network --origins o.csv --destinations d.csv \\
      --format geojson -o directions.geojson
  peabiru directions poa.network --origins o.csv --destinations d.csv \\
      --format osrm --geometry geojson -o directions.jsonl";
const MATCH_EXAMPLES: &str = "\
Examples:
  peabiru match data/poa --trace ride.gpx --format geojson -o ride.geojson
  peabiru match data/poa --trace points.csv --table points -o points-on-streets.csv
  peabiru build data/poa --street-names --save-network poa.network
  peabiru match poa.network --trace ride.kml --table directions -o directions.csv
  peabiru match poa.network --trace ride.gpx --format osrm -o ride.jsonl";
const PARETO_EXAMPLES: &str = "\
Example:
  peabiru fares setup data/poa --base-fare 4.8 -o fares.zip
  peabiru pareto data/poa --origins o.csv --destinations d.csv --departure 2019-05-13T14:00 \\
      --fare-structure fares.zip --fare-cutoffs 0,4.8,9.6 -o frontier.csv";
const OPTIONS_EXAMPLES: &str = "\
Example:
  peabiru options data/poa --origins o.csv --destinations d.csv --departure 2019-05-13T14:00 \\
      --fare-structure fares.zip --legs legs.csv -o options.csv";
const SNAP_EXAMPLES: &str = "\
Example:
  peabiru snap data/poa --points points.csv --mode CAR -o snapped.csv";
const NETWORK_EXAMPLES: &str = "\
Examples:
  peabiru network data/poa --layer edges -o edges.geojson
  peabiru network data/poa --layer stops --format csv
  peabiru network data/poa --layer bbox";
const STREET_EDGES_EXAMPLES: &str = "\
Examples:
  peabiru build data/poa --street-names --save-network poa.network
  peabiru itineraries poa.network --origins o.csv --destinations d.csv --mode CAR \\
      --osm-link-ids -o trips.csv
  peabiru street-edges poa.network --edge-ids \"[1520, 1522, 48031]\" -o streets.csv";
const PATTERNS_EXAMPLES: &str = "\
Examples:
  peabiru patterns data/poa -o patterns.csv
  peabiru patterns data/poa --table stops -o pattern_stops.csv
  peabiru patterns data/poa --table stop_times -o stop_times.csv
  peabiru patterns data/spo --table frequencies";
const SUPPLY_EXAMPLES: &str = "\
Examples:
  peabiru supply data/poa --date 2019-05-13 -o supply.csv
  peabiru supply data/poa --date 2019-05-13 --time-bands 05:00-09:00,09:00-16:00,16:00-20:00 \\
      --by pattern --layover 300";
const VEHICLES_EXAMPLES: &str = "\
Examples:
  peabiru vehicles data/poa --date 2019-05-13 -o summary.csv
  peabiru vehicles data/poa --date 2019-05-13 --table blocks --terminal-radius 300 -o blocks.csv
  peabiru vehicles data/poa --date 2019-05-13 --table in_service --resolution 60";
const ASSIGN_EXAMPLES: &str = "\
Examples:
  peabiru assign data/poa --origins zones.csv --demand demand.csv \\
      --departure 2019-05-13T14:00 --time-window 60 -o segments.csv
  peabiru assign data/poa --origins zones.csv --demand demand.csv \\
      --departure 2019-05-13T14:00 --time-window 60 --table pairs -o pairs.csv
  peabiru assign data/poa --origins zones.csv --demand demand.csv \\
      --departure 2019-05-13T14:00 --time-window 60 --method frequency_share -o segments.csv
  peabiru assign data/poa --origins zones.csv --demand demand.csv \\
      --departure 2019-05-13T14:00 --capacity 80 --table trips -o trips.csv
  peabiru assign data/poa --origins zones.csv --demand demand.csv \\
      --departure 2019-05-13T14:00 --capacity capacities.csv --table routes
  peabiru assign data/poa --origins zones.csv --demand demand.csv \\
      --departure 2019-05-13T14:00 --capacity 80 --capacity-limit --table stops";

const SCENARIO_HELP: &str = "\
The scenario file is a JSON list of modifications, applied in order. Each
is an object with \"type\". The types \"scale_frequency\", \"remove_trips\" and
\"adjust_speed\" take \"route_id\" (one id or a list, as in the feed), and
may narrow the trips of those routes with \"direction_id\" (0 or 1),
\"pattern\" (one number or a list, as `peabiru patterns` shows them),
\"trip_id\" (one id or a list) and a time of day \"start\" and \"end\"
(\"HH:MM\" or \"HH:MM:SS\", the end not included; a trip is in it when it
leaves its first stop then, a frequency period for the part inside it).
\"scale_frequency\" and \"adjust_speed\" take a \"factor\" above 0;
\"adjust_speed\" may take \"from_stop_id\" and \"to_stop_id\" (feed_id:stop_id)
to change the running times between those two stops only.

Three more types change the lines. \"add_stops\" takes \"stops\", a list of
{\"stop_id\", \"lat\", \"lon\"} (and maybe \"stop_name\"): new stops, linked to
the streets as those of a feed. \"add_route\" takes \"route_id\" (a new id),
\"stops\" (the ids of the stops it calls at, in order), \"headways\" (a list
of {\"start\", \"end\", \"headway\"}: a departure every \"headway\" seconds in
each period) and either \"speed\" (km/h along the streets between the
stops) or \"times\" (the seconds of each stretch between two stops); it may
take \"dwell\" (seconds at each stop in between), \"mode\" (BUS by default),
\"route_short_name\", \"direction_id\" and \"service_id\" (a service of the
network; every day by default). \"reroute\" takes \"route_id\" and the keys
that narrow the trips, \"from_stop_id\" and \"to_stop_id\", and sends the
trips from the one to the other by the stops of \"via\" (a list, none by
default) with \"speed\" or \"times\", and maybe \"dwell\".

  [
    {\"type\": \"add_stops\", \"stops\": [{\"stop_id\": \"new:1\", \"lat\": -30.03, \"lon\": -51.22}]},
    {\"type\": \"add_route\", \"route_id\": \"N1\", \"stops\": [\"poa_eptc:100\", \"new:1\", \"poa_eptc:215\"],
     \"headways\": [{\"start\": \"06:00\", \"end\": \"20:00\", \"headway\": 600}], \"speed\": 20},
    {\"type\": \"reroute\", \"route_id\": \"T9\", \"from_stop_id\": \"poa_eptc:100\",
     \"to_stop_id\": \"poa_eptc:215\", \"via\": [\"new:1\"], \"times\": [120, 150]}
  ]

  [
    {\"type\": \"scale_frequency\", \"route_id\": \"T9\", \"factor\": 2,
     \"start\": \"06:00\", \"end\": \"09:00\"},
    {\"type\": \"remove_trips\", \"route_id\": [\"A141\", \"A142\"], \"direction_id\": 1},
    {\"type\": \"adjust_speed\", \"route_id\": \"T9\", \"factor\": 1.2}
  ]

Every command takes the same file with --transit-scenario and runs on the
scenario network. A network saved with a scenario keeps its summary: this
command without --transit-scenario prints it.

Examples:
  peabiru scenario data/poa --transit-scenario peak.json -o summary.csv
  peabiru scenario data/poa --transit-scenario peak.json --save-network peak.network
  peabiru supply peak.network --date 2019-05-13 -o supply.csv
  peabiru matrix data/poa --origins points.csv --mode WALK,TRANSIT \\
      --departure 2019-05-13T14:00 --transit-scenario peak.json -o ttm.csv";

/// How the network is built.
#[derive(Args, Clone)]
pub struct NetworkArgs {
    /// A directory with one .pbf file, GTFS .zip feeds and an optional
    /// .tif raster, an OpenStreetMap .pbf file, or a network saved with
    /// --save-network
    #[arg(value_name = "NETWORK")]
    pub network: PathBuf,
    /// A GTFS feed to load with a .pbf NETWORK (repeat for several; they
    /// load in the order given)
    #[arg(long, value_name = "FEED.zip", help_heading = "Network")]
    pub gtfs: Vec<PathBuf>,
    /// An elevation raster for a .pbf NETWORK
    #[arg(long, value_name = "RASTER.tif", help_heading = "Network")]
    pub tif: Option<PathBuf>,
    /// Slope costs for walking and cycling from the raster [default: TOBLER
    /// with a raster, NONE without]
    #[arg(long, value_enum, ignore_case = true, help_heading = "Network")]
    pub elevation: Option<ElevationArg>,
    /// Build the network from feeds with GTFS errors of priority HIGH,
    /// which are refused otherwise (a warning per feed)
    #[arg(long, help_heading = "Network")]
    pub ignore_gtfs_errors: bool,
    /// Keep the names, numbers and destinations of the streets with the
    /// network, for `peabiru directions` and `peabiru street-edges` (the network and its file take
    /// more room; no other result changes)
    #[arg(long, help_heading = "Network")]
    pub street_names: bool,
    /// Build the hierarchy of the car trips and keep it with the network:
    /// `peabiru directions` and the car trips of `peabiru itineraries` then
    /// take milliseconds whatever the distance, with the same times (the
    /// build takes longer, the network and its file more room)
    #[arg(long, help_heading = "Network")]
    pub car_hierarchy: bool,
    /// Know the tolls, the ferries and the unpaved streets, for --avoid of
    /// `peabiru directions` and `peabiru itineraries`, which then say the
    /// metres of each, and for `peabiru street-edges`, which has them and
    /// the surface of each street. The ferries that take cars become streets
    /// for them, so that the results of the mode CAR change where there is
    /// one
    #[arg(long, help_heading = "Network")]
    pub road_features: bool,
    /// Slow cars down by the surface of the streets: on each, the speed is
    /// multiplied by the factor of its surface (the lowest, when the tag has
    /// several values) or tracktype, and has the speed of its smoothness, in
    /// km/h, for its highest. With values, in place of these of its own:
    /// paved=1, rough_paved=0.9, cobble=0.7, compacted=0.8, gravel=0.65,
    /// earth=0.55, soft=0.35, intermediate=80, bad=40, very_bad=20,
    /// horrible=10, very_horrible=5, impassable=5
    #[arg(
        long,
        value_name = "NAME=VALUE,...",
        value_delimiter = ',',
        num_args = 0..=1,
        require_equals = true,
        help_heading = "Network"
    )]
    pub surface_speeds: Option<Vec<String>>,
    /// Keep only what a car needs: the streets open to cars, their names
    /// and turn restrictions. The network and its file are smaller, the
    /// results of the mode CAR are those of the network of the same .pbf
    /// file without feeds, and the other modes are an error; there is no
    /// public transport, so no GTFS feed may be given
    #[arg(long, conflicts_with_all = ["gtfs", "tif", "elevation"], help_heading = "Network")]
    pub car_only: bool,
    /// Save the network to this file once built, to give as NETWORK later
    /// and skip the build
    #[arg(long, value_name = "FILE", help_heading = "Network")]
    pub save_network: Option<PathBuf>,
    /// With --save-network, save it so that it is used from the file
    /// without being read whole: a command given it starts at once, whatever
    /// its size, and takes the memory of the parts it uses. `peabiru
    /// verify` checks such a file, which no other command does whole; it
    /// must not be changed while in use
    #[arg(long, requires = "save_network", help_heading = "Network")]
    pub mappable: bool,
    /// Keep the network built from a directory in its file peabiru.network
    /// and read it from there next time, while the directory's files and
    /// the build options are the same (the file the packages'
    /// build_network(cache = TRUE) uses)
    #[arg(long, help_heading = "Network")]
    pub cache: bool,
    /// Apply a public transport scenario to the network: a JSON file with
    /// a list of modifications (see `peabiru scenario --help`); the
    /// command then runs on the scenario network, and --save-network
    /// saves it
    #[arg(long, value_name = "FILE.json", help_heading = "Network")]
    pub transit_scenario: Option<PathBuf>,
    /// Worker threads; 0 uses every core
    #[arg(long, value_name = "N", default_value_t = 0, help_heading = "Network")]
    pub threads: usize,
    /// No progress lines on standard error (warnings are still shown)
    #[arg(long, short, global = true)]
    pub quiet: bool,
}

/// The network of a command that can read its travel times from a table
/// instead: `NetworkArgs` with NETWORK optional, and `--travel-times`.
#[derive(Args, Clone)]
pub struct TimesOrNetworkArgs {
    /// A directory with one .pbf file, GTFS .zip feeds and an optional
    /// .tif raster, an OpenStreetMap .pbf file, or a network saved with
    /// --save-network (not with --travel-times)
    #[arg(value_name = "NETWORK")]
    pub network: Option<PathBuf>,
    /// A table to use instead of routing on a network: CSV with from_id
    /// (demand point), to_id (site) and travel_time_pXX for --percentile
    /// (or travel_time), as `peabiru matrix` writes it, or distance, as
    /// `peabiru distance` does. A pair that is absent or has an empty
    /// time is unreachable; rows of other points are ignored. The points
    /// then need only their id, and neither NETWORK nor the options of
    /// the network, routing, limits, fares and scenario may be given
    #[arg(
        long,
        value_name = "FILE.csv",
        help_heading = "Points",
        conflicts_with_all = [
            "network", "gtfs", "tif", "elevation", "ignore_gtfs_errors", "street_names",
            "car_hierarchy", "road_features", "surface_speeds", "car_only", "save_network", "mappable", "cache", "transit_scenario", "mode",
            "mode_egress",
            "departure", "time_window", "max_rides", "max_walk_time", "max_bike_time",
            "max_car_time", "max_trip_duration", "walk_speed", "bike_speed", "max_lts",
            "draws_per_minute", "seed", "fare_structure", "max_fare", "new_carspeeds",
            "carspeed_scale", "new_lts", "street_engine",
        ]
    )]
    pub travel_times: Option<PathBuf>,
    /// A GTFS feed to load with a .pbf NETWORK (repeat for several; they
    /// load in the order given)
    #[arg(long, value_name = "FEED.zip", help_heading = "Network")]
    pub gtfs: Vec<PathBuf>,
    /// An elevation raster for a .pbf NETWORK
    #[arg(long, value_name = "RASTER.tif", help_heading = "Network")]
    pub tif: Option<PathBuf>,
    /// Slope costs for walking and cycling from the raster [default: TOBLER
    /// with a raster, NONE without]
    #[arg(long, value_enum, ignore_case = true, help_heading = "Network")]
    pub elevation: Option<ElevationArg>,
    /// Build the network from feeds with GTFS errors of priority HIGH,
    /// which are refused otherwise (a warning per feed)
    #[arg(long, help_heading = "Network")]
    pub ignore_gtfs_errors: bool,
    /// Keep the names, numbers and destinations of the streets with the
    /// network, for `peabiru directions` and `peabiru street-edges` (the network and its file take
    /// more room; no other result changes)
    #[arg(long, help_heading = "Network")]
    pub street_names: bool,
    /// Build the hierarchy of the car trips and keep it with the network:
    /// `peabiru directions` and the car trips of `peabiru itineraries` then
    /// take milliseconds whatever the distance, with the same times (the
    /// build takes longer, the network and its file more room)
    #[arg(long, help_heading = "Network")]
    pub car_hierarchy: bool,
    /// Know the tolls, the ferries and the unpaved streets, for --avoid of
    /// `peabiru directions` and `peabiru itineraries`, which then say the
    /// metres of each, and for `peabiru street-edges`, which has them and
    /// the surface of each street. The ferries that take cars become streets
    /// for them, so that the results of the mode CAR change where there is
    /// one
    #[arg(long, help_heading = "Network")]
    pub road_features: bool,
    /// Slow cars down by the surface of the streets: on each, the speed is
    /// multiplied by the factor of its surface (the lowest, when the tag has
    /// several values) or tracktype, and has the speed of its smoothness, in
    /// km/h, for its highest. With values, in place of these of its own:
    /// paved=1, rough_paved=0.9, cobble=0.7, compacted=0.8, gravel=0.65,
    /// earth=0.55, soft=0.35, intermediate=80, bad=40, very_bad=20,
    /// horrible=10, very_horrible=5, impassable=5
    #[arg(
        long,
        value_name = "NAME=VALUE,...",
        value_delimiter = ',',
        num_args = 0..=1,
        require_equals = true,
        help_heading = "Network"
    )]
    pub surface_speeds: Option<Vec<String>>,
    /// Keep only what a car needs: the streets open to cars, their names
    /// and turn restrictions. The network and its file are smaller, the
    /// results of the mode CAR are those of the network of the same .pbf
    /// file without feeds, and the other modes are an error; there is no
    /// public transport, so no GTFS feed may be given
    #[arg(long, conflicts_with_all = ["gtfs", "tif", "elevation"], help_heading = "Network")]
    pub car_only: bool,
    /// Save the network to this file once built, to give as NETWORK later
    /// and skip the build
    #[arg(long, value_name = "FILE", help_heading = "Network")]
    pub save_network: Option<PathBuf>,
    /// With --save-network, save it so that it is used from the file
    /// without being read whole: a command given it starts at once, whatever
    /// its size, and takes the memory of the parts it uses. `peabiru
    /// verify` checks such a file, which no other command does whole; it
    /// must not be changed while in use
    #[arg(long, requires = "save_network", help_heading = "Network")]
    pub mappable: bool,
    /// Keep the network built from a directory in its file peabiru.network
    /// and read it from there next time, while the directory's files and
    /// the build options are the same (the file the packages'
    /// build_network(cache = TRUE) uses)
    #[arg(long, help_heading = "Network")]
    pub cache: bool,
    /// Apply a public transport scenario to the network: a JSON file with
    /// a list of modifications (see `peabiru scenario --help`); the
    /// command then runs on the scenario network, and --save-network
    /// saves it
    #[arg(long, value_name = "FILE.json", help_heading = "Network")]
    pub transit_scenario: Option<PathBuf>,
    /// Worker threads; 0 uses every core
    #[arg(long, value_name = "N", default_value_t = 0, help_heading = "Network")]
    pub threads: usize,
    /// No progress lines on standard error (warnings are still shown)
    #[arg(long, short, global = true)]
    pub quiet: bool,
}

impl TimesOrNetworkArgs {
    /// The network to build, when one was given.
    pub fn network(&self) -> Option<NetworkArgs> {
        self.network.clone().map(|network| NetworkArgs {
            network,
            gtfs: self.gtfs.clone(),
            tif: self.tif.clone(),
            elevation: self.elevation,
            ignore_gtfs_errors: self.ignore_gtfs_errors,
            street_names: self.street_names,
            car_hierarchy: self.car_hierarchy,
            road_features: self.road_features,
            surface_speeds: self.surface_speeds.clone(),
            car_only: self.car_only,
            save_network: self.save_network.clone(),
            mappable: self.mappable,
            cache: self.cache,
            transit_scenario: self.transit_scenario.clone(),
            threads: self.threads,
            quiet: self.quiet,
        })
    }
}

#[derive(ValueEnum, Clone, Copy, PartialEq, Eq)]
#[value(rename_all = "UPPER")]
pub enum ElevationArg {
    None,
    Tobler,
    Minetti,
}

/// Origins and destinations.
#[derive(Args, Clone)]
pub struct PointsArgs {
    /// Origins: CSV with id, lon, lat
    #[arg(long, value_name = "FILE.csv", help_heading = "Points")]
    pub origins: PathBuf,
    /// Destinations: CSV with id, lon, lat [default: the origins]
    #[arg(long, value_name = "FILE.csv", help_heading = "Points")]
    pub destinations: Option<PathBuf>,
}

/// Modes and departure.
#[derive(Args, Clone)]
pub struct ModeArgs {
    /// Comma-separated modes: one of WALK, BICYCLE, CAR, and TRANSIT (every
    /// transit mode) or any of TRAM, SUBWAY, RAIL, BUS, FERRY, CABLE_CAR,
    /// GONDOLA, FUNICULAR [default: WALK, or the command's]
    #[arg(
        long,
        value_name = "MODES",
        value_delimiter = ',',
        help_heading = "Routing"
    )]
    pub mode: Option<Vec<String>>,
    /// The mode from the last stop to the destination: WALK, BICYCLE or CAR
    #[arg(
        long,
        value_name = "MODE",
        default_value = "WALK",
        help_heading = "Routing"
    )]
    pub mode_egress: String,
}

/// The street parts of a trip.
#[derive(Args, Clone)]
pub struct StreetArgs {
    /// Longest walk in minutes (Inf: the trip limit)
    #[arg(
        long,
        value_name = "MIN",
        default_value = "Inf",
        help_heading = "Limits"
    )]
    pub max_walk_time: String,
    /// Longest bicycle ride in minutes (Inf: the trip limit)
    #[arg(
        long,
        value_name = "MIN",
        default_value = "Inf",
        help_heading = "Limits"
    )]
    pub max_bike_time: String,
    /// Longest drive in minutes (Inf: the trip limit)
    #[arg(
        long,
        value_name = "MIN",
        default_value = "Inf",
        help_heading = "Limits"
    )]
    pub max_car_time: String,
    /// Longest trip in minutes
    #[arg(
        long,
        value_name = "MIN",
        default_value = "120",
        help_heading = "Limits"
    )]
    pub max_trip_duration: String,
    /// Walking speed, km/h
    #[arg(
        long,
        value_name = "KMH",
        default_value = "3.6",
        help_heading = "Limits"
    )]
    pub walk_speed: String,
    /// Cycling speed, km/h
    #[arg(
        long,
        value_name = "KMH",
        default_value = "12",
        help_heading = "Limits"
    )]
    pub bike_speed: String,
    /// Highest level of traffic stress (1 to 4) a cyclist rides on
    #[arg(long, value_name = "LTS", default_value = "2", help_heading = "Limits")]
    pub max_lts: String,
}

/// Public transport.
#[derive(Args, Clone)]
pub struct TransitArgs {
    /// Departure date and time, YYYY-MM-DDTHH:MM (seconds optional) (local time of the
    /// network); required with public transport
    #[arg(long, value_name = "DATETIME", help_heading = "Routing")]
    pub departure: Option<String>,
    /// Minutes of departures from --departure over which trips are routed
    #[arg(
        long,
        value_name = "MIN",
        default_value = "10",
        help_heading = "Routing"
    )]
    pub time_window: String,
    /// Most public transport rides in a trip
    #[arg(long, value_name = "N", default_value = "3", help_heading = "Limits")]
    pub max_rides: String,
}

/// Monte Carlo draws of frequency-based feeds.
#[derive(Args, Clone)]
pub struct DrawArgs {
    /// Monte Carlo draws per departure minute (frequency-based GTFS)
    #[arg(long, value_name = "N", default_value = "5", help_heading = "Routing")]
    pub draws_per_minute: String,
    /// Seed of the Monte Carlo draws (results with frequencies are
    /// reproducible only with one)
    #[arg(
        long,
        value_name = "N",
        allow_hyphen_values = true,
        help_heading = "Routing"
    )]
    pub seed: Option<String>,
}

/// Fares.
#[derive(Args, Clone)]
pub struct FareArgs {
    /// A fare structure (.zip, as `peabiru fares setup` or the packages'
    /// write_fare_structure() write it): routes with fares
    #[arg(long, value_name = "FILE.zip", help_heading = "Fares")]
    pub fare_structure: Option<PathBuf>,
    /// Highest fare a trip may cost (needs --fare-structure)
    #[arg(
        long,
        value_name = "FARE",
        default_value = "Inf",
        help_heading = "Fares"
    )]
    pub max_fare: String,
}

/// Scenarios of car speeds and traffic stress.
#[derive(Args, Clone)]
pub struct ScenarioArgs {
    /// New car speeds: CSV with osm_id, max_speed, speed_type (km/h or
    /// scale), or GeoJSON polygons with poly_id, scale, priority
    #[arg(long, value_name = "FILE", help_heading = "Scenario")]
    pub new_carspeeds: Option<PathBuf>,
    /// Factor of the car speeds --new-carspeeds leaves out (all of them
    /// without it)
    #[arg(long, value_name = "X", default_value = "1", help_heading = "Scenario")]
    pub carspeed_scale: String,
    /// New levels of traffic stress: CSV with osm_id, lts, or GeoJSON lines
    /// with line_id, lts, priority
    #[arg(long, value_name = "FILE", help_heading = "Scenario")]
    pub new_lts: Option<PathBuf>,
}

/// Where a table goes.
#[derive(Args, Clone)]
pub struct OutputArgs {
    /// Write the result to this file [default: standard output]
    #[arg(long, short, value_name = "FILE", help_heading = "Output")]
    pub output: Option<PathBuf>,
}

/// One CSV file per origin instead of one table.
#[derive(Args, Clone)]
pub struct OutputDirArgs {
    /// Write one CSV file per origin to this existing directory
    /// (origins routed a slice at a time)
    #[arg(
        long,
        value_name = "DIR",
        help_heading = "Output",
        conflicts_with = "output"
    )]
    pub output_dir: Option<PathBuf>,
}

#[derive(ValueEnum, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Csv,
    Geojson,
}

#[derive(ValueEnum, Clone, Copy, PartialEq, Eq)]
pub enum DirectionsFormat {
    /// A table, lines as WKT
    Csv,
    /// One feature per row
    Geojson,
    /// OSRM's answer, one JSON object per line
    Osrm,
}

#[derive(ValueEnum, Clone, Copy, PartialEq, Eq)]
pub enum OsrmGeometryArg {
    /// An encoded polyline, 6 decimal places
    Polyline6,
    /// An encoded polyline, 5 decimal places
    Polyline,
    /// A GeoJSON line
    Geojson,
}

#[derive(ValueEnum, Clone, Copy, PartialEq, Eq)]
pub enum DrivingSideArg {
    Right,
    Left,
}

#[derive(ValueEnum, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Engine {
    /// A contraction hierarchy when it pays off
    Auto,
    /// One search per origin
    Search,
    /// A contraction hierarchy
    Hierarchy,
}

#[derive(Args)]
pub struct InfoArgs {
    #[command(flatten)]
    pub net: NetworkArgs,
    /// List the dates with service: date, total_services, active_services,
    /// pct_active (check_transit_availability())
    #[arg(long)]
    pub service_dates: bool,
    /// Services running on these dates (comma-separated YYYY-MM-DD)
    #[arg(
        long,
        value_delimiter = ',',
        value_name = "DATES",
        conflicts_with = "service_dates"
    )]
    pub dates: Option<Vec<String>>,
    /// Services running on every date from this one (with --end-date)
    #[arg(long, value_name = "DATE", requires = "end_date", conflicts_with_all = ["dates", "service_dates"])]
    pub start_date: Option<String>,
    /// Last date of --start-date's range
    #[arg(long, value_name = "DATE", requires = "start_date")]
    pub end_date: Option<String>,
    /// The errors found loading each feed (get_gtfs_errors());
    /// the network is not built, so feeds it refuses can be inspected
    #[arg(long, conflicts_with_all = ["service_dates", "dates", "start_date"])]
    pub gtfs_errors: bool,
    /// What a saved network (NETWORK) is made of, without reading it: the
    /// section, what it holds, its bytes and its share of the file
    #[arg(
        long,
        conflicts_with_all = [
            "service_dates", "dates", "start_date", "gtfs_errors", "save_network",
            "transit_scenario",
        ]
    )]
    pub sections: bool,
    #[command(flatten)]
    pub out: OutputArgs,
}

#[derive(Args)]
pub struct VerifyArgs {
    /// A network saved with --save-network, with or without --mappable
    #[arg(value_name = "FILE")]
    pub file: PathBuf,
    /// No progress lines on standard error
    #[arg(long, short)]
    pub quiet: bool,
}

#[derive(Args)]
pub struct MatrixArgs {
    #[command(flatten)]
    pub net: NetworkArgs,
    #[command(flatten)]
    pub points: PointsArgs,
    #[command(flatten)]
    pub mode: ModeArgs,
    #[command(flatten)]
    pub transit: TransitArgs,
    /// Up to 5 travel-time percentiles over the time window, 1 to 99
    #[arg(
        long,
        value_name = "P",
        value_delimiter = ',',
        default_value = "50",
        help_heading = "Routing"
    )]
    pub percentiles: Vec<String>,
    #[command(flatten)]
    pub street: StreetArgs,
    #[command(flatten)]
    pub draws: DrawArgs,
    #[command(flatten)]
    pub fares: FareArgs,
    #[command(flatten)]
    pub scenario: ScenarioArgs,
    /// How street matrices are computed (the result is the same)
    #[arg(long, value_enum, default_value = "auto", help_heading = "Routing")]
    pub street_engine: Engine,
    #[command(flatten)]
    pub out: OutputArgs,
    #[command(flatten)]
    pub dir: OutputDirArgs,
}

#[derive(Args)]
pub struct ExpandedArgs {
    #[command(flatten)]
    pub net: NetworkArgs,
    #[command(flatten)]
    pub points: PointsArgs,
    #[command(flatten)]
    pub mode: ModeArgs,
    #[command(flatten)]
    pub transit: TransitArgs,
    /// Add the access, wait, ride, transfer and egress times and the
    /// number of rides of each trip
    #[arg(long, help_heading = "Output")]
    pub breakdown: bool,
    #[command(flatten)]
    pub street: StreetArgs,
    #[command(flatten)]
    pub draws: DrawArgs,
    #[command(flatten)]
    pub scenario: ScenarioArgs,
    #[command(flatten)]
    pub out: OutputArgs,
    #[command(flatten)]
    pub dir: OutputDirArgs,
}

#[derive(Args)]
pub struct ArrivalArgs {
    #[command(flatten)]
    pub net: NetworkArgs,
    #[command(flatten)]
    pub points: PointsArgs,
    #[command(flatten)]
    pub mode: ModeArgs,
    /// Arrival date and time, YYYY-MM-DDTHH:MM (seconds optional): trips leave from
    /// --max-trip-duration minutes before and must arrive by it
    #[arg(long, value_name = "DATETIME", help_heading = "Routing")]
    pub arrival: String,
    /// Add the access, wait, ride, transfer and egress times and the
    /// number of rides of each trip
    #[arg(long, help_heading = "Output")]
    pub breakdown: bool,
    /// Most public transport rides in a trip
    #[arg(long, value_name = "N", default_value = "3", help_heading = "Limits")]
    pub max_rides: String,
    #[command(flatten)]
    pub street: StreetArgs,
    #[command(flatten)]
    pub draws: DrawArgs,
    #[command(flatten)]
    pub scenario: ScenarioArgs,
    #[command(flatten)]
    pub out: OutputArgs,
    #[command(flatten)]
    pub dir: OutputDirArgs,
}

#[derive(Args)]
pub struct AccessibilityArgs {
    #[command(flatten)]
    pub net: NetworkArgs,
    #[command(flatten)]
    pub points: PointsArgs,
    /// Columns of the destinations with the opportunities to count
    #[arg(
        long,
        value_name = "COLUMNS",
        value_delimiter = ',',
        default_value = "opportunities",
        help_heading = "Accessibility"
    )]
    pub opportunities: Vec<String>,
    /// step, exponential, fixed_exponential, linear or logistic
    #[arg(
        long,
        value_name = "FUNCTION",
        default_value = "step",
        help_heading = "Accessibility"
    )]
    pub decay_function: String,
    /// Travel-time cutoffs in minutes, 1 to 120 (not with fixed_exponential)
    #[arg(
        long,
        value_name = "MIN",
        value_delimiter = ',',
        help_heading = "Accessibility"
    )]
    pub cutoffs: Option<Vec<String>>,
    /// The decay function's parameter (fixed_exponential, linear, logistic)
    #[arg(
        long,
        value_name = "X",
        allow_hyphen_values = true,
        help_heading = "Accessibility"
    )]
    pub decay_value: Option<String>,
    #[command(flatten)]
    pub mode: ModeArgs,
    #[command(flatten)]
    pub transit: TransitArgs,
    /// Up to 5 travel-time percentiles over the time window, 1 to 99
    #[arg(
        long,
        value_name = "P",
        value_delimiter = ',',
        default_value = "50",
        help_heading = "Routing"
    )]
    pub percentiles: Vec<String>,
    #[command(flatten)]
    pub street: StreetArgs,
    #[command(flatten)]
    pub draws: DrawArgs,
    #[command(flatten)]
    pub fares: FareArgs,
    #[command(flatten)]
    pub scenario: ScenarioArgs,
    #[command(flatten)]
    pub out: OutputArgs,
    #[command(flatten)]
    pub dir: OutputDirArgs,
}

/// The table `peabiru locate` writes.
#[derive(ValueEnum, Clone, Copy, PartialEq, Eq, Debug)]
pub enum LocateTable {
    /// The new sites, by what each adds
    Sites,
    /// Every candidate, with what it would add alone
    Candidates,
    /// Every demand point, with its nearest facility
    Demand,
    /// Who serves whom (with --capacity): demand point, facility, demand served
    Flows,
}

#[derive(Args)]
pub struct LocateArgs {
    #[command(flatten)]
    pub net: TimesOrNetworkArgs,
    /// Demand points: CSV with id, lon, lat (only id with --travel-times)
    #[arg(long, value_name = "FILE.csv", help_heading = "Points")]
    pub demand: PathBuf,
    /// Candidate sites: CSV with id, lon, lat (only id with --travel-times)
    #[arg(long, value_name = "FILE.csv", help_heading = "Points")]
    pub candidates: PathBuf,
    /// Facilities already open, which count first: CSV with id, lon, lat
    /// (only id with --travel-times)
    #[arg(long, value_name = "FILE.csv", help_heading = "Points")]
    pub existing: Option<PathBuf>,
    /// Column of the demand points with their weights [default: 1 each]
    #[arg(long, value_name = "COLUMN", help_heading = "Points")]
    pub demand_column: Option<String>,
    /// max_cover, set_cover, p_median or p_center
    #[arg(
        long,
        value_name = "MODEL",
        default_value = "max_cover",
        help_heading = "Location"
    )]
    pub model: String,
    /// New facilities to open (not with set_cover)
    #[arg(long, value_name = "N", default_value = "1", help_heading = "Location")]
    pub n_facilities: String,
    /// Minutes within which a demand point is covered (max_cover,
    /// set_cover); in the unit of --travel-times when it is given
    #[arg(long, value_name = "MIN", help_heading = "Location")]
    pub cutoff: Option<String>,
    /// Keep the greedy solution, without improving it by substitution
    #[arg(long, help_heading = "Location")]
    pub no_swap: bool,
    /// max_cover stops when the best site left would cover less than this
    #[arg(long, value_name = "X", default_value = "0", help_heading = "Location")]
    pub min_gain: String,
    /// set_cover covers this share of the demand, above 0 and at most 1
    #[arg(long, value_name = "X", default_value = "1", help_heading = "Location")]
    pub coverage: String,
    /// Demand one facility can serve (max_cover): a positive number, or
    /// the name of a column of the candidates (and of the existing
    /// facilities) with the capacity at each site. A site may then open
    /// more than once, and --n-facilities counts facilities
    #[arg(long, value_name = "X|COLUMN", help_heading = "Location")]
    pub capacity: Option<String>,
    /// Minutes charged to a demand point that reaches no facility
    /// (p_median, p_center) [default: twice the longest travel time]
    #[arg(long, value_name = "MIN", help_heading = "Location")]
    pub unreachable_time: Option<String>,
    #[command(flatten)]
    pub mode: ModeArgs,
    #[command(flatten)]
    pub transit: TransitArgs,
    /// The travel-time percentile over the time window, 1 to 99
    #[arg(long, value_name = "P", default_value = "50", help_heading = "Routing")]
    pub percentile: String,
    #[command(flatten)]
    pub street: StreetArgs,
    #[command(flatten)]
    pub draws: DrawArgs,
    #[command(flatten)]
    pub fares: FareArgs,
    #[command(flatten)]
    pub scenario: ScenarioArgs,
    /// How street matrices are computed (the result is the same)
    #[arg(long, value_enum, default_value = "auto", help_heading = "Routing")]
    pub street_engine: Engine,
    /// The table to write
    #[arg(long, value_enum, default_value = "sites", help_heading = "Output")]
    pub table: LocateTable,
    #[command(flatten)]
    pub out: OutputArgs,
}

/// The table `peabiru catchment` writes.
#[derive(ValueEnum, Clone, Copy, PartialEq, Eq, Debug)]
pub enum CatchmentTable {
    /// Every demand point, with its supply per unit of demand
    Demand,
    /// Every facility, with the demand in its catchment and their ratio
    Supply,
}

#[derive(Args)]
pub struct CatchmentArgs {
    #[command(flatten)]
    pub net: TimesOrNetworkArgs,
    /// Demand points: CSV with id, lon, lat (only id with --travel-times)
    #[arg(long, value_name = "FILE.csv", help_heading = "Points")]
    pub demand: PathBuf,
    /// Facilities: CSV with id, lon, lat (only id with --travel-times)
    #[arg(long, value_name = "FILE.csv", help_heading = "Points")]
    pub supply: PathBuf,
    /// Column of the demand points with their weights [default: 1 each]
    #[arg(long, value_name = "COLUMN", help_heading = "Points")]
    pub demand_column: Option<String>,
    /// Column of the facilities with their capacities [default: 1 each]
    #[arg(long, value_name = "COLUMN", help_heading = "Points")]
    pub supply_column: Option<String>,
    /// The catchment in minutes, or in the unit of --travel-times (not
    /// with fixed_exponential)
    #[arg(long, value_name = "MIN", help_heading = "Catchment")]
    pub cutoff: Option<String>,
    /// step, exponential, fixed_exponential, linear or logistic
    #[arg(
        long,
        value_name = "FUNCTION",
        default_value = "step",
        help_heading = "Catchment"
    )]
    pub decay_function: String,
    /// The decay function's parameter (fixed_exponential, linear, logistic)
    #[arg(
        long,
        value_name = "X",
        allow_hyphen_values = true,
        help_heading = "Catchment"
    )]
    pub decay_value: Option<String>,
    #[command(flatten)]
    pub mode: ModeArgs,
    #[command(flatten)]
    pub transit: TransitArgs,
    /// The travel-time percentile over the time window, 1 to 99
    #[arg(long, value_name = "P", default_value = "50", help_heading = "Routing")]
    pub percentile: String,
    #[command(flatten)]
    pub street: StreetArgs,
    #[command(flatten)]
    pub draws: DrawArgs,
    #[command(flatten)]
    pub fares: FareArgs,
    #[command(flatten)]
    pub scenario: ScenarioArgs,
    /// How street matrices are computed (the result is the same)
    #[arg(long, value_enum, default_value = "auto", help_heading = "Routing")]
    pub street_engine: Engine,
    /// The table to write
    #[arg(long, value_enum, default_value = "demand", help_heading = "Output")]
    pub table: CatchmentTable,
    #[command(flatten)]
    pub out: OutputArgs,
}

#[derive(Args)]
pub struct DistanceArgs {
    #[command(flatten)]
    pub points: PointsArgs,
    /// The longest distance kept, in metres (distance <= max-distance)
    #[arg(long, value_name = "M", allow_hyphen_values = true)]
    pub max_distance: String,
    #[command(flatten)]
    pub out: OutputArgs,
    /// No progress lines on standard error (warnings are still shown)
    #[arg(long, short)]
    pub quiet: bool,
}

/// The table `peabiru allocate` writes.
#[derive(ValueEnum, Clone, Copy, PartialEq, Eq, Debug)]
pub enum AllocateTable {
    /// One row per facility, in the order they are given: the first k
    /// rows are the answer for a budget of k
    Steps,
    /// One row per group, with how many facilities it gets
    Groups,
}

#[derive(Args)]
pub struct AllocateArgs {
    /// What each further facility adds in each group: CSV with group,
    /// marginal and, optionally, order
    #[arg(long, value_name = "FILE.csv", help_heading = "Tables")]
    pub curves: PathBuf,
    /// The groups: CSV with group, total and, optionally, covered;
    /// required by maximin (without it the shares are empty)
    #[arg(long, value_name = "FILE.csv", help_heading = "Tables")]
    pub groups: Option<PathBuf>,
    /// How many facilities to share out; fewer are given when no group
    /// has a facility left that adds anything
    #[arg(long, value_name = "N", help_heading = "Allocation")]
    pub budget: String,
    /// utilitarian (each facility where it adds most) or maximin (to the
    /// group with the lowest share of its demand covered)
    #[arg(
        long,
        value_name = "CRITERION",
        default_value = "utilitarian",
        help_heading = "Allocation"
    )]
    pub criterion: String,
    /// Column of the groups with how much the demand of each counts,
    /// above zero [default: 1 each]
    #[arg(long, value_name = "COLUMN", help_heading = "Allocation")]
    pub weights: Option<String>,
    /// Column of the groups with their priority tier, a whole number
    /// from 0, the lowest served first [default: one tier]
    #[arg(long, value_name = "COLUMN", help_heading = "Allocation")]
    pub tiers: Option<String>,
    /// Column of the groups with true or false: whether each may receive
    /// facilities [default: all may]
    #[arg(long, value_name = "COLUMN", help_heading = "Allocation")]
    pub eligible: Option<String>,
    /// The table to write
    #[arg(long, value_enum, default_value = "steps", help_heading = "Output")]
    pub table: AllocateTable,
    #[command(flatten)]
    pub out: OutputArgs,
    /// No progress lines on standard error (warnings are still shown)
    #[arg(long, short)]
    pub quiet: bool,
}

#[derive(Args)]
pub struct IsochroneArgs {
    #[command(flatten)]
    pub net: NetworkArgs,
    /// Origins: CSV with id, lon, lat
    #[arg(long, value_name = "FILE.csv", help_heading = "Points")]
    pub origins: PathBuf,
    /// Comma-separated modes, as for `peabiru matrix`
    #[arg(
        long,
        value_name = "MODES",
        value_delimiter = ',',
        default_value = "TRANSIT",
        help_heading = "Routing"
    )]
    pub mode: Vec<String>,
    /// The mode from the last stop to the destination: WALK, BICYCLE or CAR
    #[arg(
        long,
        value_name = "MODE",
        default_value = "WALK",
        help_heading = "Routing"
    )]
    pub mode_egress: String,
    /// Cutoffs in minutes (0 is added: the bands start at 0)
    #[arg(
        long,
        value_name = "MIN",
        value_delimiter = ',',
        default_value = "0,15,30",
        help_heading = "Isochrone"
    )]
    pub cutoffs: Vec<String>,
    /// Zoom of the Web Mercator grid of polygons, 9 to 12
    #[arg(
        long,
        value_name = "Z",
        default_value = "10",
        help_heading = "Isochrone"
    )]
    pub zoom: String,
    /// Street segments reached instead of polygons (polygon_output = FALSE)
    #[arg(long, help_heading = "Isochrone")]
    pub lines: bool,
    /// Travel-time percentiles of the polygons [default: 50]
    #[arg(
        long,
        value_name = "P",
        value_delimiter = ',',
        help_heading = "Isochrone"
    )]
    pub percentiles: Option<Vec<String>>,
    #[command(flatten)]
    pub transit: TransitArgs,
    #[command(flatten)]
    pub street: StreetArgs,
    #[command(flatten)]
    pub draws: DrawArgs,
    /// GeoJSON, or CSV with the geometry as WKT
    #[arg(long, value_enum, default_value = "geojson", help_heading = "Output")]
    pub format: Format,
    /// Order the rings of the polygons as isoband built with this C++
    /// library does (the result of another platform)
    #[arg(long, value_name = "LIB", hide = true)]
    pub cxx_library: Option<String>,
    #[command(flatten)]
    pub out: OutputArgs,
}

/// What a car may be kept off.
#[derive(ValueEnum, Clone, Copy, PartialEq, Eq)]
pub enum AvoidArg {
    Toll,
    Ferry,
    Unpaved,
}

#[derive(Args)]
pub struct ItinerariesArgs {
    #[command(flatten)]
    pub net: NetworkArgs,
    #[command(flatten)]
    pub points: PointsArgs,
    /// Route every origin to every destination (by default origin i to
    /// destination i, or one point to all the others)
    #[arg(long, help_heading = "Points")]
    pub all_to_all: bool,
    #[command(flatten)]
    pub mode: ModeArgs,
    #[command(flatten)]
    pub transit: TransitArgs,
    /// false: the alternatives of the multi-criteria router instead of the
    /// fastest trip
    #[arg(long, value_name = "BOOL", default_value = "true", action = clap::ArgAction::Set, help_heading = "Routing")]
    pub shortest_path: bool,
    /// Keep the car off streets with a toll, off ferries or off unpaved
    /// streets, or off several of them: toll,ferry,unpaved. Only the streets
    /// of the two points, and the way from or to a point that has no others
    /// around it, may have them. When there is no such trip, as few as
    /// possible are given up, which the column not_avoided says. Needs a
    /// network built with --road-features, and the mode CAR alone
    #[arg(
        long,
        value_name = "FEATURE",
        value_enum,
        value_delimiter = ',',
        help_heading = "Routing"
    )]
    pub avoid: Vec<AvoidArg>,
    /// With --shortest-path false: alternatives up to this many minutes
    /// slower than the fastest (0 on a network with frequency-based trips)
    #[arg(
        long,
        value_name = "MIN",
        default_value = "0",
        help_heading = "Routing"
    )]
    pub suboptimal_minutes: String,
    #[command(flatten)]
    pub street: StreetArgs,
    #[command(flatten)]
    pub fares: FareArgs,
    #[command(flatten)]
    pub scenario: ScenarioArgs,
    /// Leave the lines of the legs out
    #[arg(long, help_heading = "Output")]
    pub drop_geometry: bool,
    /// Add the OSM ways, street edges and stops of each leg
    #[arg(long, help_heading = "Output")]
    pub osm_link_ids: bool,
    /// Add the trip, pattern and stops of each ride (they join to the
    /// tables of `peabiru patterns`)
    #[arg(long, help_heading = "Output")]
    pub ride_details: bool,
    /// CSV (lines as WKT) or GeoJSON
    #[arg(long, value_enum, default_value = "csv", help_heading = "Output")]
    pub format: Format,
    #[command(flatten)]
    pub out: OutputArgs,
    /// Write one CSV file per pair to this existing directory
    #[arg(
        long,
        value_name = "DIR",
        help_heading = "Output",
        conflicts_with = "output"
    )]
    pub output_dir: Option<PathBuf>,
}

#[derive(Args)]
pub struct DirectionsArgs {
    #[command(flatten)]
    pub net: NetworkArgs,
    #[command(flatten)]
    pub points: PointsArgs,
    /// Route every origin to every destination (by default origin i to
    /// destination i, or one point to all the others)
    #[arg(long, help_heading = "Points")]
    pub all_to_all: bool,
    /// Departure date and time, YYYY-MM-DDTHH:MM (seconds optional); the
    /// times of a car do not depend on it
    #[arg(long, value_name = "DATETIME", help_heading = "Routing")]
    pub departure: Option<String>,
    /// Keep the car off streets with a toll, off ferries or off unpaved
    /// streets, or off several of them: toll,ferry,unpaved. Only the streets
    /// of the two points, and the way from or to a point that has no others
    /// around it, may have them. When there is no such trip, as few as
    /// possible are given up, which the column not_avoided says; only then is
    /// a destination on a one-way street taken to another street, the nearest
    /// with two ways. Needs a network built with --road-features
    #[arg(
        long,
        value_name = "FEATURE",
        value_enum,
        value_delimiter = ',',
        help_heading = "Routing"
    )]
    pub avoid: Vec<AvoidArg>,
    /// Longest drive in minutes (Inf: the trip limit)
    #[arg(
        long,
        value_name = "MIN",
        default_value = "Inf",
        help_heading = "Limits"
    )]
    pub max_car_time: String,
    /// Longest trip in minutes driven, those of the durations; in `peabiru
    /// itineraries` and `peabiru matrix` it is of the time from point to
    /// point, the way between each point and its street included
    #[arg(
        long,
        value_name = "MIN",
        default_value = "120",
        help_heading = "Limits"
    )]
    pub max_trip_duration: String,
    /// Walking speed between the points and the streets, km/h. That way counts
    /// in `peabiru itineraries` and `peabiru matrix`, but here for no
    /// distance, no duration and no limit: the speed changes neither the pairs
    /// with a trip nor the seconds of one (of ways that take the same, a
    /// network with the car hierarchy may give another)
    #[arg(
        long,
        value_name = "KMH",
        default_value = "3.6",
        help_heading = "Limits"
    )]
    pub walk_speed: String,
    #[command(flatten)]
    pub scenario: ScenarioArgs,
    /// Leave the lines between the maneuvers out (not with --format osrm)
    #[arg(long, help_heading = "Output")]
    pub drop_geometry: bool,
    /// CSV, GeoJSON, or the steps of OSRM's route answer: per pair, trips
    /// or not, a line {"from_id":...,"to_id":...,"osrm":{...}}
    #[arg(long, value_enum, default_value = "csv", help_heading = "Output")]
    pub format: DirectionsFormat,
    /// The lines of --format osrm [default: polyline6]
    #[arg(long, value_enum, help_heading = "Output")]
    pub geometry: Option<OsrmGeometryArg>,
    /// The side of the road the steps of --format osrm report; it changes
    /// no maneuver [default: right]
    #[arg(long, value_enum, help_heading = "Output")]
    pub driving_side: Option<DrivingSideArg>,
    #[command(flatten)]
    pub out: OutputArgs,
}

#[derive(ValueEnum, Clone, Copy, PartialEq, Eq)]
pub enum MatchTable {
    /// One row per stretch along the streets, and per gap between them
    Route,
    /// One row per point of the traces, with its place on the street
    Points,
    /// One row per maneuver, on a network with street names
    Directions,
}

#[derive(Args)]
pub struct MatchArgs {
    #[command(flatten)]
    pub net: NetworkArgs,
    /// The traces: a .gpx file (its tracks and routes), a .kml file (its
    /// lines and tracks), a .geojson or .json file (its lines, in WGS 84 or
    /// in the system its crs names), or a .csv file with lon, lat and, for
    /// more than one trace, trace_id: a row per point, in the order they were
    /// passed by, each with as many fields as the header
    #[arg(long, value_name = "FILE", help_heading = "Traces")]
    pub trace: PathBuf,
    /// What went along the traces: only CAR is supported
    #[arg(
        long,
        value_name = "MODE",
        default_value = "CAR",
        help_heading = "Matching"
    )]
    pub mode: String,
    /// Metres between a point and the streets it may be on, at most (up to
    /// 1000)
    #[arg(
        long,
        value_name = "M",
        default_value = "50",
        help_heading = "Matching"
    )]
    pub radius: String,
    /// How far the points are from where the car was, metres (their
    /// standard deviation): 10 for a phone, 5 or less for a line drawn
    /// along the streets, a fourth of --radius at most (from 0.01 to 1000)
    #[arg(
        long,
        value_name = "M",
        default_value = "10",
        help_heading = "Matching"
    )]
    pub gps_accuracy: String,
    #[command(flatten)]
    pub scenario: ScenarioArgs,
    /// The table to write [default: route, or directions with --format osrm]
    #[arg(long, value_enum, help_heading = "Output")]
    pub table: Option<MatchTable>,
    /// Leave the lines out (not with --format osrm)
    #[arg(long, help_heading = "Output")]
    pub drop_geometry: bool,
    /// CSV, GeoJSON, or the directions as OSRM's match answer: per trace a
    /// line {"trace_id":...,"osrm":{...}}
    #[arg(long, value_enum, default_value = "csv", help_heading = "Output")]
    pub format: DirectionsFormat,
    /// The lines of --format osrm [default: polyline6]
    #[arg(long, value_enum, help_heading = "Output")]
    pub geometry: Option<OsrmGeometryArg>,
    /// The side of the road the steps of --format osrm report; it changes
    /// no maneuver [default: right]
    #[arg(long, value_enum, help_heading = "Output")]
    pub driving_side: Option<DrivingSideArg>,
    #[command(flatten)]
    pub out: OutputArgs,
}

#[derive(Args)]
pub struct ParetoArgs {
    #[command(flatten)]
    pub net: NetworkArgs,
    #[command(flatten)]
    pub points: PointsArgs,
    /// Comma-separated modes, as for `peabiru matrix`
    #[arg(
        long,
        value_name = "MODES",
        value_delimiter = ',',
        default_value = "WALK,TRANSIT",
        help_heading = "Routing"
    )]
    pub mode: Vec<String>,
    /// The mode from the last stop to the destination: WALK, BICYCLE or CAR
    #[arg(
        long,
        value_name = "MODE",
        default_value = "WALK",
        help_heading = "Routing"
    )]
    pub mode_egress: String,
    #[command(flatten)]
    pub transit: TransitArgs,
    /// Up to 5 travel-time percentiles over the time window, 1 to 99
    #[arg(
        long,
        value_name = "P",
        value_delimiter = ',',
        default_value = "50",
        help_heading = "Routing"
    )]
    pub percentiles: Vec<String>,
    /// Seed of the departure times sampled in the window
    #[arg(
        long,
        value_name = "N",
        allow_hyphen_values = true,
        help_heading = "Routing"
    )]
    pub seed: Option<String>,
    #[command(flatten)]
    pub street: StreetArgs,
    /// The fare structure (.zip)
    #[arg(long, value_name = "FILE.zip", help_heading = "Fares")]
    pub fare_structure: PathBuf,
    /// The fares at which the travel time is computed
    #[arg(
        long,
        value_name = "FARES",
        value_delimiter = ',',
        required = true,
        help_heading = "Fares"
    )]
    pub fare_cutoffs: Vec<String>,
    #[command(flatten)]
    pub out: OutputArgs,
}

#[derive(Args)]
pub struct OptionsArgs {
    #[command(flatten)]
    pub net: NetworkArgs,
    #[command(flatten)]
    pub points: PointsArgs,
    /// Route every origin to every destination
    #[arg(long, help_heading = "Points")]
    pub all_to_all: bool,
    /// Comma-separated modes, as for `peabiru matrix`
    #[arg(
        long,
        value_name = "MODES",
        value_delimiter = ',',
        default_value = "WALK,TRANSIT",
        help_heading = "Routing"
    )]
    pub mode: Vec<String>,
    /// The mode from the last stop to the destination: WALK, BICYCLE or CAR
    #[arg(
        long,
        value_name = "MODE",
        default_value = "WALK",
        help_heading = "Routing"
    )]
    pub mode_egress: String,
    #[command(flatten)]
    pub transit: TransitArgs,
    /// Criteria: TIME, FARE, TRANSFERS, WALK [default: all, FARE only with
    /// --fare-structure]
    #[arg(
        long,
        value_name = "CRITERIA",
        value_delimiter = ',',
        help_heading = "Options"
    )]
    pub criteria: Option<Vec<String>>,
    /// Most options per pair (Inf: all)
    #[arg(
        long,
        value_name = "N",
        default_value = "Inf",
        help_heading = "Options"
    )]
    pub max_options: String,
    /// Seconds to which walking is rounded when trips are compared
    #[arg(long, value_name = "S", default_value = "60", help_heading = "Options")]
    pub walk_resolution: String,
    #[command(flatten)]
    pub street: StreetArgs,
    #[command(flatten)]
    pub fares: FareArgs,
    #[command(flatten)]
    pub scenario: ScenarioArgs,
    /// Write the legs of each option to this file (CSV, or GeoJSON with
    /// --format geojson)
    #[arg(long, value_name = "FILE", help_heading = "Output")]
    pub legs: Option<PathBuf>,
    /// Write each option's departure minutes to this CSV file
    #[arg(long, value_name = "FILE", help_heading = "Output")]
    pub departures: Option<PathBuf>,
    /// Leave the lines of the legs out
    #[arg(long, help_heading = "Output")]
    pub drop_geometry: bool,
    /// Add the OSM ways, street edges and stops of each leg
    #[arg(long, help_heading = "Output")]
    pub osm_link_ids: bool,
    /// Add the trip, pattern and stops of each ride (they join to the
    /// tables of `peabiru patterns`)
    #[arg(long, help_heading = "Output")]
    pub ride_details: bool,
    /// Format of --legs: CSV (lines as WKT) or GeoJSON
    #[arg(long, value_enum, default_value = "csv", help_heading = "Output")]
    pub format: Format,
    #[command(flatten)]
    pub out: OutputArgs,
    /// Write one CSV file per pair to this existing directory
    #[arg(long, value_name = "DIR", help_heading = "Output", conflicts_with_all = ["output", "legs", "departures"])]
    pub output_dir: Option<PathBuf>,
}

#[derive(Args)]
pub struct SnapArgs {
    #[command(flatten)]
    pub net: NetworkArgs,
    /// Points: CSV with id, lon, lat
    #[arg(long, value_name = "FILE.csv")]
    pub points: PathBuf,
    /// Metres within which to look for a street
    #[arg(long, value_name = "M", default_value = "1600")]
    pub radius: String,
    /// The mode the street must allow: WALK, BICYCLE or CAR
    #[arg(long, default_value = "WALK")]
    pub mode: String,
    /// CSV, or GeoJSON of the snapped points
    #[arg(long, value_enum, default_value = "csv")]
    pub format: Format,
    #[command(flatten)]
    pub out: OutputArgs,
}

#[derive(ValueEnum, Clone, Copy, PartialEq, Eq)]
pub enum Layer {
    /// Directed street edges, with their lines
    Edges,
    /// Street vertices
    Vertices,
    /// Transit stops
    Stops,
    /// One line per route and trip pattern
    Routes,
    /// The box of the street network
    Bbox,
}

#[derive(Args)]
pub struct NetworkExportArgs {
    #[command(flatten)]
    pub net: NetworkArgs,
    /// What to export
    #[arg(long, value_enum, default_value = "edges")]
    pub layer: Layer,
    /// GeoJSON, or CSV (lines as WKT, points as lon/lat)
    #[arg(long, value_enum, default_value = "geojson")]
    pub format: Format,
    #[command(flatten)]
    pub out: OutputArgs,
}

#[derive(Args)]
pub struct StreetEdgesArgs {
    #[command(flatten)]
    pub net: NetworkArgs,
    /// The edges, by the ids of the column edge_id_list of `peabiru
    /// itineraries --osm-link-ids` (or edge_index of `peabiru network`) on
    /// the same network: 12,14,20 or "[12, 14, 20]"
    #[arg(long, value_name = "IDS")]
    pub edge_ids: String,
    #[command(flatten)]
    pub out: OutputArgs,
}

/// A table of `peabiru patterns`.
#[derive(ValueEnum, Clone, Copy, PartialEq, Eq)]
pub enum PatternTable {
    /// One row per trip pattern: route, direction, mode, stops, trips
    Patterns,
    /// The stops of each pattern in order, with the distance along it
    Stops,
    /// The trips of each pattern: service, first departure, last arrival
    Trips,
    /// The times of each trip at each stop of its pattern
    #[value(name = "stop_times")]
    StopTimes,
    /// The periods of the frequency trips: start, end, headway
    Frequencies,
}

/// What a row of `peabiru supply` is the supply of.
#[derive(ValueEnum, Clone, Copy, PartialEq, Eq)]
pub enum SupplyGroup {
    /// A route and a direction
    #[value(name = "route_direction")]
    RouteDirection,
    /// A route, both directions together (no cycle time or vehicles)
    Route,
    /// A trip pattern
    Pattern,
}

#[derive(Args)]
pub struct SupplyArgs {
    #[command(flatten)]
    pub net: NetworkArgs,
    /// The date, YYYY-MM-DD
    #[arg(long, value_name = "DATE")]
    pub date: String,
    /// Time bands, comma-separated START-END with times `HH:MM[:SS]`, the
    /// end not included (hours can pass 24) [default: the whole day]
    #[arg(long, value_name = "BANDS", value_delimiter = ',')]
    pub time_bands: Option<Vec<String>>,
    /// What each row is the supply of
    ///
    /// By route and direction, the trips of a route without GTFS
    /// direction_id are one row with both directions together: its
    /// headways are about half and its vehicles about twice those of one
    /// direction (a note says how many routes are so). By pattern the
    /// directions are apart.
    #[arg(long, value_enum, default_value = "route_direction")]
    pub by: SupplyGroup,
    /// Seconds a vehicle stands at each end of a round trip
    #[arg(long, value_name = "SECONDS", default_value = "600")]
    pub layover: String,
    #[command(flatten)]
    pub out: OutputArgs,
}

/// A table of `peabiru vehicles`.
#[derive(ValueEnum, Clone, Copy, PartialEq, Eq)]
pub enum VehicleTable {
    /// One row per route and one for all: trips, vehicles, peak, hours
    Summary,
    /// The trips of each vehicle, in the order it runs them
    Blocks,
    /// Vehicles on a trip every --resolution seconds, per route and in all
    #[value(name = "in_service")]
    InService,
}

#[derive(Args)]
pub struct VehiclesArgs {
    #[command(flatten)]
    pub net: NetworkArgs,
    /// The date, YYYY-MM-DD
    #[arg(long, value_name = "DATE")]
    pub date: String,
    /// Seconds a vehicle needs at a terminal before its next trip
    #[arg(long, value_name = "SECONDS", default_value = "0")]
    pub layover: String,
    /// Seconds between the times of the table in_service
    #[arg(long, value_name = "SECONDS", default_value = "300")]
    pub resolution: String,
    /// Metres within which two terminals of a route are one place
    #[arg(long, value_name = "METRES", default_value = "0")]
    pub terminal_radius: String,
    /// The table to write (CSV; times in seconds after midnight)
    #[arg(long, value_enum, default_value = "summary")]
    pub table: VehicleTable,
    #[command(flatten)]
    pub out: OutputArgs,
}

#[derive(Args)]
pub struct ScenarioCommandArgs {
    #[command(flatten)]
    pub net: NetworkArgs,
    #[command(flatten)]
    pub out: OutputArgs,
}

#[derive(Args)]
pub struct PatternsArgs {
    #[command(flatten)]
    pub net: NetworkArgs,
    /// The table to write (CSV; times in seconds after midnight)
    #[arg(long, value_enum, default_value = "patterns")]
    pub table: PatternTable,
    #[command(flatten)]
    pub out: OutputArgs,
}

/// A table of `peabiru assign`.
#[derive(ValueEnum, Clone, Copy, PartialEq, Eq)]
pub enum AssignTable {
    /// One row per pattern and pair of consecutive stops with passengers:
    /// the load (joins to `peabiru patterns --table stops`)
    Segments,
    /// One row per stop: boardings, alightings, transfers
    Stops,
    /// One row per route and direction: boardings, passenger-km,
    /// passenger-hours, the largest load and where
    Routes,
    /// One row per row of the demand: trips assigned, direct and
    /// unassigned, mean times of the assigned
    Pairs,
    /// One row per trip and pair of consecutive stops with passengers: the
    /// load of each vehicle of the timetable (of each period of a
    /// frequency-based trip); --method shortest only (joins to `peabiru
    /// patterns --table stop_times`)
    Trips,
}

#[derive(Args)]
pub struct AssignArgs {
    #[command(flatten)]
    pub net: NetworkArgs,
    #[command(flatten)]
    pub points: PointsArgs,
    /// The demand: CSV with from_id, to_id and trips (the trips of the
    /// whole departure window; they may be fractional)
    #[arg(long, value_name = "FILE.csv", help_heading = "Points")]
    pub demand: PathBuf,
    #[command(flatten)]
    pub mode: ModeArgs,
    #[command(flatten)]
    pub transit: TransitArgs,
    /// How trips are chosen: shortest (the trips of each departure minute
    /// all take the fastest trip of that minute, by the timetable) or
    /// frequency_share (the service of the window as lines with
    /// frequencies: at each stop the first vehicle of the attractive lines
    /// is boarded, and they share the passengers by frequency)
    #[arg(
        long,
        value_name = "METHOD",
        default_value = "shortest",
        help_heading = "Routing"
    )]
    pub method: String,
    /// With --method frequency_share: the expected wait for the first
    /// vehicle of lines that together pass every h seconds is FACTOR x h
    /// [default: 0.5, vehicles evenly spaced; 1: vehicles at random]
    #[arg(long, value_name = "FACTOR", help_heading = "Routing")]
    pub wait_factor: Option<f64>,
    /// The capacity of the vehicles, for the load against it (capacity
    /// and load_factor in the tables segments and trips, max_load_factor
    /// in routes): passengers per vehicle on every route, or a CSV with
    /// capacity and, per row, route_id (and direction_id, blank for both
    /// directions) or mode (BUS, SUBWAY, ...). A rule of a route and
    /// direction wins over one of the route, which wins over one of the
    /// mode; routes without a rule have no capacity (blank columns). It
    /// changes no load unless --capacity-limit
    #[arg(long, value_name = "X|FILE.csv", help_heading = "Routing")]
    pub capacity: Option<String>,
    /// With --capacity and --method shortest: the capacity as a limit. A
    /// traveller who does not fit in a vehicle is left at the stop and
    /// waits for a later vehicle or goes another way, worked out again from
    /// there; those on board keep their places and those who reached the
    /// stop first board first. The tables then have the loads that fit and
    /// the boardings refused (denied_boardings in segments, stops, routes
    /// and trips, and denied_travellers, each traveller refused there
    /// counted once; denied, not_served and extra_time in pairs)
    #[arg(long, help_heading = "Routing")]
    pub capacity_limit: bool,
    #[command(flatten)]
    pub street: StreetArgs,
    /// The table to write (CSV)
    #[arg(long, value_enum, default_value = "segments", help_heading = "Output")]
    pub table: AssignTable,
    #[command(flatten)]
    pub out: OutputArgs,
}

#[derive(Subcommand)]
pub enum FaresCommand {
    /// A fare structure for a network where every ride and every discounted
    /// transfer costs --base-fare (setup_fare_structure())
    #[command(
        after_help = "Example:\n  peabiru fares setup data/poa --base-fare 4.8 --by MODE -o fares.zip"
    )]
    Setup(FaresSetupArgs),
    /// Check a fare structure (.zip) and print its settings and tables, or
    /// write its CSV files to a directory (read_fare_structure())
    #[command(
        after_help = "Examples:\n  peabiru fares read fares.zip\n  peabiru fares read fares.zip --output-dir fares/"
    )]
    Read(FaresReadArgs),
    /// Make a fare structure (.zip) from a directory of its CSV files,
    /// checked and written as the packages' write_fare_structure() writes it
    #[command(
        after_help = "Example:\n  peabiru fares write fares/ -o fares.zip --network data/poa"
    )]
    Write(FaresWriteArgs),
}

#[derive(Args)]
pub struct FaresSetupArgs {
    #[command(flatten)]
    pub net: NetworkArgs,
    /// The fare of every ride and discounted transfer
    #[arg(long, value_name = "FARE")]
    pub base_fare: String,
    /// One fare type per MODE, AGENCY_ID or AGENCY_NAME, or a single GENERIC one
    #[arg(long, default_value = "MODE")]
    pub by: String,
    /// The .zip file to write
    #[arg(long, short, value_name = "FILE.zip")]
    pub output: PathBuf,
}

#[derive(Args)]
pub struct FaresReadArgs {
    /// The fare structure (.zip)
    #[arg(value_name = "FILE.zip")]
    pub file: PathBuf,
    /// Encoding of the CSV files: UTF-8, Latin-1 or unknown
    #[arg(long, default_value = "UTF-8")]
    pub encoding: String,
    /// Also check it against a network's routes
    #[command(flatten)]
    pub check: CheckNetwork,
    /// Write the five CSV files of the structure to this directory
    #[arg(long, value_name = "DIR")]
    pub output_dir: Option<PathBuf>,
}

#[derive(Args)]
pub struct CheckNetwork {
    /// A network (directory or .pbf) to check the structure's routes against
    #[arg(long, value_name = "NETWORK")]
    pub network: Option<PathBuf>,
    /// GTFS feeds of a .pbf --network
    #[arg(long, value_name = "FEED.zip")]
    pub gtfs: Vec<PathBuf>,
}

#[derive(Args)]
pub struct FaresWriteArgs {
    /// A directory with the structure's CSV files (global_settings.csv,
    /// fares_per_type.csv, fares_per_transfer.csv, fares_per_route.csv)
    #[arg(value_name = "DIR")]
    pub dir: PathBuf,
    /// Encoding of the CSV files: UTF-8, Latin-1 or unknown
    #[arg(long, default_value = "UTF-8")]
    pub encoding: String,
    #[command(flatten)]
    pub check: CheckNetwork,
    /// The .zip file to write
    #[arg(long, short, value_name = "FILE.zip")]
    pub output: PathBuf,
}
