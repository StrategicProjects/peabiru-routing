# peabiru-cli

`peabiru`, the command-line tool of
[peabiru](https://github.com/StrategicProjects/peabiru-routing): multimodal
routing on OpenStreetMap and GTFS from the shell, without R, Python or Java.
The engine is a Rust port of Conveyal's [R5](https://github.com/conveyal/r5) routing engine.
It builds a network from an OpenStreetMap `.pbf` extract, GTFS feeds and,
optionally, an elevation raster, and writes travel-time matrices,
accessibility, isochrones, detailed itineraries, fares and network exports
as CSV or GeoJSON. The engine is the crate
[`peabiru-core`](https://crates.io/crates/peabiru-core), the same as behind
the R, Python and JavaScript packages, so the numbers are theirs: the options take those packages' argument names in
kebab-case, with the same defaults and checks.

> **Authorship.** peabiru is an independent project. Its routing model is that of
> Conveyal's [R5](https://github.com/conveyal/r5), and its fare calculator and parts of its trip
> planner are translated from [r5r](https://github.com/ipea/r5r) (Ipea); both are
> MIT-licensed, and their notices are kept in `LICENSE-THIRD-PARTY`. peabiru is not
> affiliated with or endorsed by Conveyal, Ipea or the r5r team. The port was written
> with the assistance of AI coding tools.

## Install

```sh
cargo install peabiru-cli      # Rust 1.81 or later; installs the binary `peabiru`
```

From a checkout of the repository: `cargo build --release -p peabiru-cli`
(the binary is `target/release/peabiru`).

## Inputs and outputs

- **Network**: a directory with one OpenStreetMap `.pbf` file, any number of
  GTFS `.zip` feeds and an optional `.tif` elevation raster (lower-case extensions; the feeds in the order
  the file system lists them); or a `.pbf` file with `--gtfs feed.zip`
  (repeatable, loaded in the order given) and `--tif raster.tif`. With a
  raster, walking and cycling have slope costs (`--elevation TOBLER`, the
  default, `MINETTI` or `NONE`). A feed with GTFS errors of priority HIGH
  is refused (`peabiru info DIR --gtfs-errors` lists
  them; `--ignore-gtfs-errors` builds anyway). The network is built in
  memory for each command, in about a second for a city of the size of
  Porto Alegre. `--save-network FILE`, on any command, also writes the
  network to a file, which every command takes as its network later and
  reads in a fraction of the time of building it (`peabiru build DIR
  --save-network city.network`, then `peabiru matrix city.network ...`);
  the R, Python and JavaScript packages read and write the same file. A
  file that is incomplete, damaged or of another version of the format is
  refused, with a message that says which. `--cache`, with a directory as
  NETWORK, keeps the network in the directory's file `peabiru.network` and
  reads it from there next time, while the directory's files (by name,
  size and modification time) and the build options are the same, and
  builds it again otherwise; the R and Python packages'
  `build_network(cache = TRUE)` use the same file. `--street-names` keeps
  the names, numbers and destinations of the streets with the network, for
  `peabiru directions` and `peabiru street-edges`; a network saved with them is in format 2 of the
  file, which peabiru 0.1.10 and earlier do not read. `--car-hierarchy`
  prepares the car trips when the network is built and keeps the result with
  it: `peabiru directions` and the car trips of `peabiru itineraries` then
  take milliseconds each, across a country too, with the same times (of ways that
  take the same time, another may be given). It is worth it on large
  networks that are saved: building one takes longer (seconds for a state,
  minutes for a country), and the file is in format 3 and two to
  three times as large. The travel-time matrices do not use it, nor do car trips with
  `--new-carspeeds` or `--carspeed-scale`. `--mappable`, with
  `--save-network`, writes a file (format 4) that commands use where it is
  instead of reading it whole: they start at once, whatever its size, and take
  the memory of the parts they use. It is some tenths larger, public transport is
  still read whole, and on Windows so is the file. Only its
  header and lengths are checked when it is used: run `peabiru verify
  city.network` once after copying or downloading one, and do not write to it
  while a command uses it. `peabiru verify` finds damage, and cannot tell a file
  made up on purpose: if you distribute network files, publish a cryptographic
  hash of them (such as SHA-256) or sign them. `peabiru info city.network --sections` lists
  what the space of a saved file goes to. `--car-only` keeps the streets a
  car may use and nothing else, for a smaller file (by a fifth for Chile, by
  more than two fifths for Helsinki, which has more paths): car trips are those
  of the same `.pbf` file without feeds, and other modes, GTFS feeds and rasters are refused.
  `--road-features` makes the network know the streets with a toll, the unpaved ones and
  the ferries that take cars, which become streets for them: `peabiru directions` and
  `peabiru itineraries --mode CAR` then say how many metres of each a trip has, and
  `--avoid toll,ferry,unpaved`, or any of the three, keeps trips off them (the
  column `not_avoided` says what could not be avoided). `--surface-speeds` slows cars
  down on streets with a bad surface, by a table of this project's own that
  `--surface-speeds=gravel=0.7,earth=0.5` changes.
- **Points**: CSV files with a header and the columns `id`, `lon` and `lat`
  (WGS 84), found by name, quoted fields allowed (RFC 4180). Accessibility
  reads its opportunity columns from the destinations.
- **Results**: CSV on standard output, or in `-o FILE`; geometries as
  GeoJSON (`--format geojson`) or as WKT in a CSV column; `--output-dir`
  writes one CSV file per origin (or pair). Missing
  values are empty fields. Progress and warnings go to standard error
  (`-q` silences the progress).
- **Exit status**: 0 done, 1 a file or network that cannot be read or
  written, 2 a bad argument, 130 interrupted. Ctrl-C stops a computation
  between origins.

## A tour

The examples use the São Paulo sample of the repository,
`r/inst/extdata/spo` (cut from the sample data of the r5r project; map data © OpenStreetMap
contributors, under the Open Database License, see `LICENSE-THIRD-PARTY`),
with 27 points in `spo_points.csv`.

```console
$ peabiru info r/inst/extdata/spo
network: r/inst/extdata/spo
street vertices: 2609
street edges: 5518
turn restrictions: 0
bounding box: -46.6477135 -23.5653412 -46.6113004 -23.5371085 (xmin ymin xmax ymax)
elevation: NONE
car hierarchy: no
feeds: spo_gtfs
stops: 654 (148 linked to the streets)
trip patterns: 36
services: 6
frequency-based trips: yes
service dates: 2008-01-01 to 2020-05-01 (4505 dates with service)
warnings: 0
```

A travel-time matrix by public transport (`travel_time_matrix()`): origins
and destinations are the same points unless `--destinations` is given.

```console
$ peabiru matrix r/inst/extdata/spo --origins r/inst/extdata/spo/spo_points.csv \
    --mode WALK,TRANSIT --departure 2019-05-13T14:00 --percentiles 25,50,75 --seed 42
peabiru matrix: network built: 2609 street vertices, 654 stops and 36 trip patterns from 1 feed (0.04 s)
from_id,to_id,travel_time_p25,travel_time_p50,travel_time_p75
89a8100c00fffff,89a8100c00fffff,0,0,0
89a8100c00fffff,89a8100c007ffff,7,7,7
89a8100c00fffff,89a8100c077ffff,10,10,10
...
peabiru matrix: 27 x 27 pairs, 729 rows (0.09 s)
```

Cumulative accessibility to jobs within 30 and 60 minutes
(`accessibility()`):

```console
$ peabiru accessibility r/inst/extdata/spo --origins r/inst/extdata/spo/spo_points.csv \
    --opportunities jobs --mode WALK,TRANSIT --departure 2019-05-13T14:00 \
    --cutoffs 30,60 --seed 42 -q
id,opportunity,percentile,cutoff,accessibility
89a8100c00fffff,jobs,50,30,95249
89a8100c00fffff,jobs,50,60,110736
89a8100c007ffff,jobs,50,30,110282
...
```

Walking isochrones as GeoJSON (`isochrone()`; `--lines` for the street
segments reached instead of polygons):

```console
$ peabiru isochrone r/inst/extdata/spo --origins one.csv --mode WALK --cutoffs 10,20 -q -o walk.geojson
```

The other commands:

| Command | What it writes | R function |
|---|---|---|
| `info` (`build`) | the network's size, feeds, elevation, warnings; `--service-dates`, `--dates`, `--start-date`/`--end-date`; `--gtfs-errors` | `build_network()`, `check_transit_availability()`, `get_gtfs_errors()` |
| `matrix` | travel times by a street mode or public transport | `travel_time_matrix()` |
| `expanded` | every trip by departure minute and draw (`--breakdown`) | `expanded_travel_time_matrix()` |
| `arrival` | the latest departure arriving by `--arrival` | `arrival_travel_time_matrix()` |
| `accessibility` | opportunities reached, with five decay functions | `accessibility()` |
| `isochrone` | polygons or street segments by cutoff | `isochrone()` |
| `itineraries` | trips leg by leg, with their lines; alternatives with `--shortest-path false`; the trip, pattern and stops of each ride with `--ride-details`; on a network with frequency-based trips, expected waits (column `expected_wait`, and a note on stderr) | `detailed_itineraries()` |
| `directions` | driving directions of the fastest car trip of each pair, one row per maneuver: `type` and `modifier` (`turn`, `right`), the exit of a roundabout, the street after it with its number and destinations, `distance` and `duration` (metres and seconds driven; the way between the points and the streets, which `itineraries` and `matrix` count, is not in them) to the next one, bearings, place and line; on a network built with `--street-names`. `--format osrm` writes per pair one line of JSON, `{"from_id":...,"to_id":...,"osrm":{...}}`, with the steps of OSRM's route answer (`--geometry polyline6\|polyline\|geojson`, `--driving-side`); a pair without a trip has the code `NoRoute` | `driving_directions()` |
| `match` | map matching: the streets that the lines or GPS traces of `--trace` (`.gpx`, `.kml`, `.geojson`, `.csv`) follow by car. `--table route` (the default) has one row per stretch along the streets, with `distance`, `duration`, `edge_ids` and line, and one per gap between them, where the trace is on no street and keeps its line; `points` one row per point, with its street edge, the metres along it (`offset`) and to it (`distance`) and its place; `directions` the columns of `directions` with `trace_id` and `stretch` in place of the ids, on a network built with `--street-names`. `--format osrm` writes per trace one line of JSON, `{"trace_id":...,"osrm":{...}}`, in the shape of OSRM's match answer. `--radius` (50 m) and `--gps-accuracy` (10 m) say how far the points may be from the streets | `match_trace()` |
| `pareto` | travel time against fare at each of `--fare-cutoffs` | `pareto_frontier()` |
| `options` | the trips not dominated on time, fare, transfers and walking (`--legs`, `--departures`) | `trip_options()` |
| `locate` | where to open new facilities: maximal covering, set covering, p-median or p-center (`--model`, `--n-facilities`, `--cutoff`, `--existing`, `--capacity` (a number or a column of the sites), `--coverage`; `--table flows` for who serves whom) | `locate_facilities()` |
| `catchment` | supply against demand around each place: the two-step floating catchment area | `floating_catchment()` |
| `distance` | the pairs of points at most `--max-distance` metres apart in a straight line, with the distance; no network | `distance_matrix()` |
| `allocate` | a budget of facilities shared among groups from what each further facility adds in each (`--curves`, `--groups`, `--budget`, `--criterion utilitarian\|maximin`, `--weights`, `--tiers`, `--eligible`; `--table steps\|groups`); no network | `allocate_budget()` |
| `snap` | where points meet the streets | `find_snap()` |
| `network` | `--layer edges`, `vertices`, `stops`, `routes` or `bbox` | `street_network_to_sf()`, `transit_network_to_sf()`, `street_network_bbox()` |
| `street-edges` | the name, number, destination, exit, `highway` tag, class and length of the street edges `--edge-ids` (those of the column `edge_id_list` of `itineraries --osm-link-ids`), on a network built with `--street-names`; on one built with `--road-features`, also its `surface` and whether it has a `toll`, is a `ferry` or is `unpaved` | `street_edges()` |
| `patterns` | the trip patterns and timetables as tables: `--table patterns`, `stops`, `trips`, `frequencies` or `stop_times` | `transit_patterns()` |
| `supply` | trips, headways, running times, vehicle-hours and vehicle-kilometres per route and time band on `--date` (`--time-bands 06:00-09:00,09:00-16:00`, `--by route_direction\|route\|pattern`, `--layover`) | `transit_supply()` |
| `vehicles` | the vehicles that run the trips of `--date` (`--layover`, `--resolution`, `--terminal-radius`; `--table summary`, `blocks` or `in_service`) | `transit_vehicles()` |
| `assign` | a table of demand (`--demand`: `from_id`, `to_id`, `trips`) loaded on public transport, all or nothing per departure minute or, with `--method frequency_share`, shared among lines by frequency: `--table segments` (passengers per pattern and pair of consecutive stops), `stops`, `routes`, `pairs` or `trips` (per trip, `shortest`); `--capacity` adds the load against the capacity of the vehicles, and `--capacity-limit` (`shortest`) leaves at the stop those who do not fit, to wait for a later vehicle or go another way | `assign_demand()` |
| `scenario` | what each modification of a public transport scenario does, one row per modification; the scenario is a JSON file given with `--transit-scenario`, which every command takes to run on the scenario network (`--save-network` keeps it) | `apply_transit_scenario()`, `transit_scenario_summary()` |
| `fares setup`, `fares read`, `fares write` | fare structures (`.zip` files of five CSV tables) | `setup_fare_structure()`, `read_fare_structure()`, `write_fare_structure()` |
| `completions` | shell completions (bash, zsh, fish, elvish, PowerShell) | |

The steps of `directions --format osrm` are not always those OSRM would give
for the same way: every road that ends at another, to both sides, is an
`end of road`; a `new name` is told only when both the name and the number
change and the street is followed for 200 m; `rotary` and `roundabout turn`
are not used; two turns to opposite sides less than 30 m apart that go
straight on are one junction; the bearing of a ring is that at its junction;
and every way out of a ring open to cars counts for `exit`, but for the
service ways passed (`highway=service`: driveways, car parks).

The traces of `match`: each segment of a track and each route of a GPX file,
each line and `gx:Track` of a KML file, each line of a GeoJSON file, and the
rows of a CSV file with `lon`, `lat` and, for more than one trace,
`trace_id`, in the order the points were passed by. In the first three the id
is the name of the track, placemark or feature (of GeoJSON, the first it has
of `trace_id` and `id` in its properties, its own `id`, and `name`) when no
other has it, and else its number; the second line of the same one has `/2`
after it. Times and heights are not read, and a KMZ has to be unzipped first.
GeoJSON is in WGS 84 or in the system that its `crs` names, which is
converted: SIRGAS 2000, SAD69, Corrego Alegre 1970-72, the UTM zones of these
and of WGS 84, Brazil Polyconic and Pseudo-Mercator (x first, then y). Any
other `crs`, or one that is a link, is an error; geometries other than lines
are left out, with a warning.
`--gps-accuracy` is the standard deviation of the points: 5 or less for a line
drawn along the streets, which then gives back even loops of a few tens of
metres; with noisier points raise `--radius` too, to four times it or more, or
the trace breaks where a point is farther from its street.

Every command has `--help` with its options and an example, for instance:

```console
$ peabiru fares setup r/inst/extdata/spo --base-fare 4.4 -o fares.zip
$ peabiru pareto data/poa --origins o.csv --destinations d.csv \
    --departure 2019-05-13T14:00 --fare-structure fares.zip --fare-cutoffs 0,4.8,9.6
$ peabiru matrix data/poa --origins points.csv --mode CAR \
    --new-carspeeds congestion.csv --carspeed-scale 0.8
```

`locate` and `catchment` take a table instead of a network with
`--travel-times FILE.csv` (`from_id`, `to_id` and `travel_time_pXX`,
`travel_time` or `distance`: what `peabiru matrix` and `peabiru distance`
write). The points then need only their `id`, and the options of the
network and of routing are refused:

```console
$ peabiru distance --origins homes.csv --destinations wells.csv --max-distance 1000 -o near.csv
$ peabiru locate --travel-times near.csv --demand homes.csv --candidates wells.csv \
    --n-facilities 5 --cutoff 1000
```

Scenarios (`--new-carspeeds`, `--carspeed-scale`, `--new-lts`) take CSV
tables (`osm_id,max_speed,speed_type`; `osm_id,lts`) or GeoJSON polygons
(`poly_id`, `scale`, `priority`) and lines (`line_id`, `lts`, `priority`).

A public transport scenario (`--transit-scenario FILE.json`, on every
command) is a JSON list of modifications, applied in order to the
timetable; the command then runs on the scenario network, and `peabiru
scenario` prints what each modification changed:

```console
$ cat peak.json
[
  {"type": "scale_frequency", "route_id": "T9", "factor": 2, "start": "06:00", "end": "09:00"},
  {"type": "adjust_speed", "route_id": "T9", "factor": 1.2},
  {"type": "remove_trips", "route_id": ["A141", "A142"], "direction_id": 1}
]
$ peabiru scenario data/poa --transit-scenario peak.json --save-network peak.network
$ peabiru supply peak.network --date 2019-05-13 -o supply.csv
$ peabiru matrix data/poa --origins points.csv --mode WALK,TRANSIT \
    --departure 2019-05-13T14:00 --transit-scenario peak.json -o ttm.csv
```

Each modification has a `type` (`scale_frequency`, `remove_trips` or
`adjust_speed`) and a `route_id` (one id or a list), and may narrow the
trips with `direction_id`, `pattern`, `trip_id` and a time of day `start`
and `end` (`"HH:MM"`); `scale_frequency` and `adjust_speed` take a
`factor`, and `adjust_speed` a stretch from `from_stop_id` to
`to_stop_id`. Three more types change the lines: `add_stops` (a list
`stops` of `{"stop_id", "lat", "lon"}`), `add_route` (a new `route_id`
along `stops`, with `headways`, a list of `{"start", "end", "headway"}`,
and `speed` in km/h or `times` in seconds for each stretch) and `reroute`
(the trips of `route_id` go from `from_stop_id` to `to_stop_id` by the
stops of `via`, with `speed` or `times`):

```json
[
  {"type": "add_stops", "stops": [{"stop_id": "new:1", "lat": -30.03, "lon": -51.22}]},
  {"type": "add_route", "route_id": "N1", "stops": ["poa_eptc:100", "new:1", "poa_eptc:215"],
   "headways": [{"start": "06:00", "end": "20:00", "headway": 600}], "speed": 20},
  {"type": "reroute", "route_id": "T9", "from_stop_id": "poa_eptc:100",
   "to_stop_id": "poa_eptc:215", "via": ["new:1"], "times": [120, 150]}
]
```

`peabiru scenario --help` has the rules. A key that is not one of a
type's, and a modification that selects no trip, are errors.

Differences from the R package: the departure is a date and clock time
without a time zone, read as the network's local time; without
`--departure`, street-only commands use the current time in UTC (the R package uses
the current local time; it only shows in the itineraries'
`departure_time`); polygons and lines are written as built, without the
`sf::st_make_valid()` the R package applies (as the Python and JavaScript
packages return them).

## Licence

MIT AND Apache-2.0 AND BSD-3-Clause: see `LICENSE-MIT`,
`LICENSE-THIRD-PARTY` (the works the engine derives from) and
`LICENSE-RUST-CRATES` (the crates compiled into the binary).

