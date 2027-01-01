# peabiru <img src="man/figures/logo.png" align="right" height="139" alt="peabiru hexagon logo" />

<!-- badges: start -->
[![CI](https://github.com/StrategicProjects/peabiru-routing/actions/workflows/ci.yml/badge.svg)](https://github.com/StrategicProjects/peabiru-routing/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](https://github.com/StrategicProjects/peabiru-routing/blob/main/LICENSE-MIT)
[![Lifecycle: experimental](https://img.shields.io/badge/lifecycle-experimental-orange.svg)](https://lifecycle.r-lib.org/articles/stages.html#experimental)
[![R >= 4.2](https://img.shields.io/badge/R-%3E%3D%204.2-blue.svg)](https://github.com/StrategicProjects/peabiru-routing/tree/main/r)
[![DOI](https://zenodo.org/badge/DOI/10.5281/zenodo.24125477.svg)](https://doi.org/10.5281/zenodo.24125477)
<!-- After the first release on CRAN, uncomment:
[![CRAN status](https://www.r-pkg.org/badges/version/peabiru)](https://CRAN.R-project.org/package=peabiru)
-->
<!-- badges: end -->

Travel-time matrices, accessibility, isochrones and detailed itineraries by
walking, cycling, driving and public transport, with fares, slope costs and
scenarios, on networks built from an OpenStreetMap extract, GTFS public
transport feeds and an optional elevation raster. It is a Rust port of Conveyal's [R5](https://github.com/conveyal/r5) routing engine.
The routing engine is written in Rust and runs inside
the R session: no Java is needed, and the network is built once, in memory,
and reused by every call. The same engine is behind the Python and
JavaScript packages and the command-line tool of the same name.

> **Authorship.** peabiru is an independent project. Its routing model is that of
> Conveyal's [R5](https://github.com/conveyal/r5), and its fare calculator and parts of its trip
> planner are translated from [r5r](https://github.com/ipea/r5r) (Ipea); both are
> MIT-licensed, and their notices are kept in `LICENSE-THIRD-PARTY`. peabiru is not
> affiliated with or endorsed by Conveyal, Ipea or the r5r team. The port was written
> with the assistance of AI coding tools.

Website: <https://strategicprojects.github.io/peabiru-routing/> (this
package's documentation is at
<https://strategicprojects.github.io/peabiru-routing/r/>).

<a href="https://strategicprojects.github.io/peabiru-routing/r/articles/recife-metropolitan.html"><img src="https://raw.githubusercontent.com/StrategicProjects/peabiru-routing/main/site/assets/figures/isochrones-rmr.svg" width="480" alt="Four maps of central Recife, one per mode, with the areas reached from Praça do Derby within 15, 30 and 45 minutes walking, cycling, driving and by public transport."></a>

| Function | What it computes |
|---|---|
| `build_network()` | a network from one `.pbf`, any number of GTFS feeds and an optional elevation raster (`.tif`); with `cache = TRUE`, kept in the data directory and read from there next time; with `street_names = TRUE`, with the names of the streets; with `car_hierarchy = TRUE`, with the car trips prepared, for networks as large as a country; with `car_only = TRUE`, with the streets of cars alone; with `road_features = TRUE`, knowing its tolls, ferries and unpaved streets; with `surface_speeds`, with cars slower on bad surfaces |
| `save_network()`, `load_network()`, `verify_network()` | a built network kept in a file, and read back in a fraction of the time of building it, or with `mappable = TRUE` used from the file without reading it whole; and the check of all of a file |
| `travel_time_matrix()` | travel times by `"WALK"`, `"BICYCLE"`, `"CAR"` or public transport (`"TRANSIT"` or any of its modes, reached by walking, bicycle or car), with percentiles over a departure window |
| `accessibility()` | opportunities reachable from each origin, with five decay functions |
| `expanded_travel_time_matrix()` | the trip of every departure minute, with its breakdown |
| `arrival_travel_time_matrix()` | the latest trip that arrives by a given time |
| `isochrone()` | the areas or street segments reached within each cutoff |
| `detailed_itineraries()` | the legs of each trip, with their lines (the fastest trip, or the alternatives) |
| `driving_directions()` | what a driver is told along the fastest car trip: maneuvers, streets, metres and seconds between them, as a table or as a route answer of OSRM; off tolls, ferries or unpaved streets with `avoid` |
| `match_trace()`, `read_trace()` | map matching: the streets that lines and GPS traces (tables of points, `sf`, GPX, KML, GeoJSON, CSV) follow by car, as a route, point by point or as driving directions |
| `setup_fare_structure()`, `read_fare_structure()`, `write_fare_structure()` | fare structures, which the routing functions take as `fare_structure` |
| `pareto_frontier()` | the trade-off between travel time and fare |
| `find_snap()`, `street_network_bbox()`, `street_network_to_sf()`, `transit_network_to_sf()` | where points snap, and the street and transit networks as `sf` |
| `street_edges()` | the name, number, destination, exit, class and length of street edges, such as those an itinerary goes along; on a network with road features, also the surface, tolls, ferries and unpaved streets |
| `transit_patterns()` | the trip patterns, their stops, the trips, the periods of the frequency trips and the stop times of a network, as tables |
| `transit_supply()` | trips, headways, running times, vehicle-hours and vehicle-kilometres per route and time band, with a planning estimate of the cycle time and of the vehicles |
| `transit_vehicles()` | the vehicles that run the trips of a date: the trips of each vehicle, the vehicles in service along the day and a summary per route |
| `apply_transit_scenario()`, with `scale_frequency()`, `remove_trips()`, `adjust_speed()`, `add_stops()`, `add_route()` and `reroute()` | a new network with public transport changed (more or fewer departures, trips removed, faster or slower running, new stops, new routes, trips sent another way), to compare with the one it came from; `transit_scenario_summary()` counts what changed |
| `check_transit_availability()`, `get_gtfs_errors()` | the dates with service, and the errors in the GTFS feeds |
| `assign_demand()` | a table of demand loaded on public transport: passengers per route segment, boardings and transfers per stop, totals per route (by the timetable, all or nothing per departure minute, or shared among lines by frequency; the load against the capacity of the vehicles reported, not acted on) |
| `trip_options()` | the trips not dominated on time, fare, transfers and walking |
| `locate_facilities()` | where to open new facilities: maximal covering (with capacities, and a bound on the optimum), full or partial set covering, p-median, p-center |
| `floating_catchment()` | supply against demand around each place: the two-step floating catchment area |
| `allocate_budget()` | a budget of facilities shared among areas: where the next one adds most, or the worst-off area first |
| `distance_matrix()` | straight-line distances between two sets of points, for service standards that are distances |

The routing functions also take scenarios of car speeds (`new_carspeeds`,
`carspeed_scale`) and of traffic stress for cyclists (`new_lts`). What
peabiru does not support stops with an error that says so, for instance a
fare structure that names a fare calculator (a `type`) instead of fare
rules; nothing is silently ignored.

## Installation

From GitHub, with [Rust](https://rustup.rs) installed (`cargo` and
`rustc` 1.81 or later):

```r
# install.packages("pak")
pak::pak("StrategicProjects/peabiru-routing@r-package")

# or, with remotes
# install.packages("remotes")
remotes::install_github("StrategicProjects/peabiru-routing@r-package")
```

The branch `r-package` holds the released package with the sources of the
routing engine, so nothing else is downloaded while it compiles (about a
minute). The development version is in the directory `r/` of the branch
`main`: clone the repository and run `R CMD INSTALL r`.

## Example

```r
library(peabiru)

data_path <- system.file("extdata/spo", package = "peabiru")
network <- build_network(data_path)
points <- read.csv(file.path(data_path, "spo_points.csv"))

ttm <- travel_time_matrix(
  network, points, points,
  mode = c("WALK", "TRANSIT"),
  departure_datetime = as.POSIXct("2019-05-13 14:00:00", tz = "America/Sao_Paulo"),
  percentiles = c(25, 50, 75),
  seed = 42
)
```

## Class of the results

The functions return tibbles by default (`sf` tibbles for the results with
a geometry). `options(peabiru.output = "data.frame")` gives base data
frames and `options(peabiru.output = "data.table")` `data.table`s; the
rows, columns and values are the same whatever the class. There is also a
[comparison with r5r](https://strategicprojects.github.io/peabiru-routing/r/articles/coming-from-r5r.html).

## Documentation

The package website is built from this directory with pkgdown, together with
the rest of the project's documentation: run `site/build.sh` at the root of
the repository and open `_site/r/index.html`. It has a getting-started
vignette and articles on travel-time matrices, accessibility, expanded and
arrival matrices, detailed itineraries, fares, elevation, scenarios,
inspecting a network, how the engine works, and benchmarks. To go from points to maps with sf, dplyr and ggplot2, start with
["peabiru with sf and the tidyverse"](https://strategicprojects.github.io/peabiru-routing/r/articles/sf-tidyverse.html):
an sf grid in any coordinate reference system, the routing functions with
the native pipe, dplyr on the tibbles they return, joins back to the
geometry and `geom_sf()` maps.

## Licence and credits

MIT. The routing model follows Conveyal's R5 (MIT), from which the routing
logic is ported. The functions are modelled on those of
[r5r](https://github.com/ipea/r5r) (MIT, Ipea): the fare calculator and parts
of the trip planner are translated from its Java code, many functions share
their names, arguments and result layouts with r5r's, and the sample
network is cut from the São Paulo sample data of the r5r project.

The notices of the works peabiru derives from are in
`inst/LICENSE-THIRD-PARTY`. The package's compiled code also contains Rust
crates by other authors (extendr, miniz_oxide and others): they are listed
in `inst/AUTHORS`, with their licence texts in `inst/LICENSE-RUST-CRATES`.
