# peabiru (Python) <img src="https://raw.githubusercontent.com/StrategicProjects/peabiru-routing/main/site/assets/logo-mark.svg" align="right" width="64" height="64" alt="peabiru logo">

[![CI](https://github.com/StrategicProjects/peabiru-routing/actions/workflows/ci.yml/badge.svg)](https://github.com/StrategicProjects/peabiru-routing/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](https://github.com/StrategicProjects/peabiru-routing/blob/main/LICENSE-MIT)
[![Lifecycle: experimental](https://img.shields.io/badge/lifecycle-experimental-orange.svg)](https://lifecycle.r-lib.org/articles/stages.html#experimental)
[![Python 3.9+](https://img.shields.io/badge/python-3.9%2B-blue.svg)](https://github.com/StrategicProjects/peabiru-routing/tree/main/python)
[![PyPI](https://img.shields.io/pypi/v/peabiru.svg)](https://pypi.org/project/peabiru/)

Multimodal routing on [OpenStreetMap](https://www.openstreetmap.org) street
networks and [GTFS](https://gtfs.org) public transport: travel-time
matrices, accessibility, minute-by-minute (expanded) and arrival-time
matrices, isochrones, detailed itineraries and transit fares, by walking,
cycling, driving and public transport, with slope costs from an elevation
raster and scenarios of car speeds and traffic stress.
It is a Rust port of Conveyal's [R5](https://github.com/conveyal/r5) routing engine.

> **Authorship.** peabiru is an independent project. Its routing model is that of
> Conveyal's [R5](https://github.com/conveyal/r5), and its fare calculator and parts of its trip
> planner are translated from [r5r](https://github.com/ipea/r5r) (Ipea); both are
> MIT-licensed, and their notices are kept in `LICENSE-THIRD-PARTY`. peabiru is not
> affiliated with or endorsed by Conveyal, Ipea or the r5r team. The port was written
> with the assistance of AI coding tools.

The routing engine is written in Rust and runs inside the Python process:
no Java is needed, the network is built once in memory and reused by every
call, and the results are `pandas.DataFrame`s. The same Rust core powers
the R package of the same name.

<a href="https://strategicprojects.github.io/peabiru-routing/python/example-recife-metropolitan/"><img src="https://raw.githubusercontent.com/StrategicProjects/peabiru-routing/main/site/assets/figures/isochrones-rmr.svg" width="480" alt="Four maps of central Recife, one per mode, with the areas reached from Praça do Derby within 15, 30 and 45 minutes walking, cycling, driving and by public transport."></a>

Worked examples (isochrones, access to jobs on a grid, how much a trip
varies) are in the [documentation](https://strategicprojects.github.io/peabiru-routing/python/).

```python
import datetime as dt
import peabiru

network = peabiru.build_network(peabiru.sample_data_path())
points = peabiru.sample_points()          # id, lon, lat, opportunities

ttm = peabiru.travel_time_matrix(
    network, points, points,
    mode=["WALK", "TRANSIT"],
    departure_datetime=dt.datetime(2019, 5, 13, 14, 0),
    percentiles=[25, 50, 75],
    seed=42,
)

access = peabiru.accessibility(
    network, points, points,
    opportunities_colnames="jobs",
    mode="BICYCLE",
    decay_function="logistic",
    cutoffs=[15, 30],
    decay_value=5,
)
```

| Function | What it computes |
|---|---|
| `build_network(data_path)` | a network from a directory with one `.pbf` and any GTFS `.zip`; with `cache=True`, kept in the directory and read from there next time; with `street_names=True`, with the names of the streets; with `car_hierarchy=True`, with the car trips prepared, for networks as large as a country; with `car_only=True`, with the streets of cars alone; with `road_features=True`, knowing its tolls, ferries and unpaved streets; with `surface_speeds`, with cars slower on bad surfaces |
| `save_network(network, path)`, `load_network(path)`, `verify_network(path)` | a built network kept in a file, and read back in a fraction of the time of building it, or with `mappable=True` used from the file without reading it whole; and the check of all of a file (a `Network` can also be pickled) |
| `travel_time_matrix(...)` | travel times between every origin and destination |
| `accessibility(...)` | cumulative or decay-weighted access to opportunities |
| `expanded_travel_time_matrix(...)` | travel times minute by minute, with a breakdown of each trip |
| `arrival_travel_time_matrix(...)` | the latest trip that arrives by a given time |
| `isochrone(...)` | the areas or street segments reached within each cutoff |
| `detailed_itineraries(...)` | the legs of each trip, with their lines |
| `driving_directions(...)` | what a driver is told along the fastest car trip: maneuvers, streets, metres and seconds between them, as a table or as a route answer of OSRM; off tolls, ferries or unpaved streets with `avoid` |
| `match_trace(...)`, `read_trace(path)` | map matching: the streets that lines and GPS traces (tables of points, GeoDataFrames, GPX, KML, GeoJSON, CSV) follow by car, as a route, point by point or as driving directions |
| `setup_fare_structure(...)`, `pareto_frontier(...)` | transit fares, and the trade-off between travel time and fare |
| `find_snap(...)`, `street_network_to_sf(...)`, `get_gtfs_errors(...)`, ... | where points snap, the streets, stops and routes of a network, the errors of its GTFS feeds |
| `street_edges(network, edge_ids)` | the name, number, destination, exit, class and length of street edges, such as those an itinerary goes along; on a network with road features, also the surface, tolls, ferries and unpaved streets |
| `transit_patterns(network)` | the trip patterns, their stops, the trips, the periods of the frequency trips and the stop times of a network, as tables |
| `transit_supply(network, date)` | trips, headways, running times, vehicle-hours and vehicle-kilometres per route and time band, with a planning estimate of the cycle time and of the vehicles |
| `transit_vehicles(network, date)` | the vehicles that run the trips of a date: the trips of each vehicle, the vehicles in service along the day and a summary per route |
| `assign_demand(network, demand, origins, destinations, ...)` | a table of demand loaded on public transport: passengers per route segment, boardings and transfers per stop, totals per route (by the timetable, all or nothing per departure minute, or shared among lines by frequency; the load against the capacity of the vehicles reported, not acted on) |
| `apply_transit_scenario(network, modifications)` | a new network with public transport changed by `scale_frequency()`, `remove_trips()`, `adjust_speed()`, `add_stops()`, `add_route()` and `reroute()` (more or fewer departures, trips removed, faster or slower running, new stops, new routes, trips sent another way), to compare with the one it came from; `transit_scenario_summary()` counts what changed |
| `trip_options(...)` | the trips not dominated on time, fare, transfers and walking |
| `locate_facilities(...)` | where to open new facilities: maximal covering (with capacities, and a bound on the optimum), full or partial set covering, p-median, p-center |
| `floating_catchment(...)` | supply against demand around each place: the two-step floating catchment area |
| `allocate_budget(...)` | a budget of facilities shared among areas: where the next one adds most, or the worst-off area first |
| `distance_matrix(...)` | straight-line distances between two sets of points, for service standards that are distances |

Points are `pandas.DataFrame`s with `id`, `lon` and `lat` (or, with
geopandas installed, a `GeoDataFrame` of points in EPSG:4326); results are
`pandas.DataFrame`s in long format (`GeoDataFrame`s for geometries). A
request peabiru does not support (a fare structure that names a fare
calculator instead of fare rules, expanded matrices by a street mode
alone, ...) is an error that says so; nothing is silently ignored.

## Install

```sh
pip install peabiru
pip install "peabiru[geo]"     # with geopandas
```

Requires Python 3.9 or later and pandas. The release builds wheels for
Linux with glibc (x86_64 and aarch64), macOS (arm64 and x86_64) and Windows
(x64), one wheel per platform for every Python from 3.9. There are no wheels for
Linux with musl (Alpine) or for Windows on Arm: there pip builds the package
from the source distribution, which needs a Rust toolchain (rustc 1.81 or
later).

From a clone of the repository (needs a Rust toolchain):

```sh
cd python
maturin develop --uv --release
```

## Development

```sh
cd python
uv venv && uv pip install pandas pytest geopandas
maturin develop --uv
.venv/bin/python -m pytest                         # tests, doc examples, doctests
uv pip install "mkdocs>=1.6" "mkdocs-material>=9.5" "mkdocstrings[python]>=0.26"
.venv/bin/mkdocs build --strict                    # documentation site in site/
```

## The engine

The engine is written in Rust; it is a port of Conveyal's
[R5](https://github.com/conveyal/r5) (MIT), and the fare calculator and
parts of the trip planner are translated from the Java code of
[r5r](https://github.com/ipea/r5r) (MIT), on whose functions the
interface is modelled. How they relate, and how the
results are checked, is described in
[the comparison with r5r](https://strategicprojects.github.io/peabiru-routing/python/coming-from-r5/).

## Sample data

`peabiru.sample_data_path()` is a small network of Sao Paulo, cut from the
sample data of the r5r project. Its `spo_osm.pbf` contains map data (c)
OpenStreetMap contributors, available under the
[Open Database License](https://www.openstreetmap.org/copyright), and
`spo_gtfs.zip` is a GTFS feed of SPTrans, without `shapes.txt`. Their sources are detailed in `LICENSE-THIRD-PARTY`.

## License

MIT. peabiru ports R5 (MIT, Conveyal), parts of r5r (MIT, r5r contributors)
and parts of Apache Commons Math (Apache-2.0); their notices and licence texts are in `LICENSE-THIRD-PARTY`,
shipped with the package. The compiled extension module also contains code
from the Rust crates pyo3, miniz_oxide and others (MIT, Apache-2.0 and
similar licences); their licences are in `LICENSE-RUST-CRATES`, also shipped
with the package.

