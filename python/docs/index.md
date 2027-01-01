# peabiru

[![CI](https://github.com/StrategicProjects/peabiru-routing/actions/workflows/ci.yml/badge.svg)](https://github.com/StrategicProjects/peabiru-routing/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](https://github.com/StrategicProjects/peabiru-routing/blob/main/LICENSE-MIT)
[![Lifecycle: experimental](https://img.shields.io/badge/lifecycle-experimental-orange.svg)](https://lifecycle.r-lib.org/articles/stages.html#experimental)
[![Python 3.9+](https://img.shields.io/badge/python-3.9%2B-blue.svg)](#install)
[![PyPI](https://img.shields.io/pypi/v/peabiru.svg)](https://pypi.org/project/peabiru/)

peabiru computes travel-time matrices and accessibility on multimodal
transport networks (walking, cycling, driving and public transport) built
from an [OpenStreetMap](https://www.openstreetmap.org) extract and
[GTFS](https://gtfs.org) feeds. It is a Rust port of Conveyal's [R5](https://github.com/conveyal/r5) routing engine.

> **Authorship.** peabiru is an independent project. Its routing model is that of
> Conveyal's [R5](https://github.com/conveyal/r5), and its fare calculator and parts of its trip
> planner are translated from [r5r](https://github.com/ipea/r5r) (Ipea); both are
> MIT-licensed, and their notices are kept in `LICENSE-THIRD-PARTY`. peabiru is not
> affiliated with or endorsed by Conveyal, Ipea or the r5r team. The port was written
> with the assistance of AI coding tools.

The routing engine is written in Rust and runs inside the Python process:
no Java is needed, the network is built once in memory and reused by every
call, and results come back as `pandas.DataFrame`s. The same Rust core
powers the R package of the same name, with the same functions and
arguments. See also [the comparison with r5r](coming-from-r5.md).

| Function | What it computes |
|---|---|
| [`build_network()`](reference.md#peabiru.build_network) | a network from a directory with one `.pbf` and any GTFS `.zip` |
| [`travel_time_matrix()`](travel-time-matrices.md) | travel times between every origin and destination |
| [`accessibility()`](accessibility.md) | cumulative or decay-weighted access to opportunities |
| [`expanded_travel_time_matrix()`](expanded-arrival.md) | travel times minute by minute, with a breakdown of each trip |
| [`arrival_travel_time_matrix()`](expanded-arrival.md#arrival-matrices) | the latest trip that arrives by a given time |
| [`isochrone()`](example-isochrones.md) | the areas or street segments reached within each cutoff |
| [`detailed_itineraries()`](itineraries.md) | the legs of each trip, with their lines |
| [`driving_directions()`](driving-directions.md) | what a driver is told along a car trip, maneuver by maneuver |
| [`match_trace()`](map-matching.md), [`read_trace()`](map-matching.md#traces) | the streets that lines and GPS traces follow by car |
| [`setup_fare_structure()`](fares.md), [`pareto_frontier()`](fares.md#the-pareto-frontier) | transit fares, and the trade-off between travel time and fare |
| [`find_snap()`](network-inspection.md), [`street_network_to_sf()`](network-inspection.md#streets), ... | where points snap, the streets, stops and routes of a network |
| [`street_edges()`](network-inspection.md#the-names-of-the-streets) | the names, numbers and destinations of the streets an itinerary goes along |
| [`get_gtfs_errors()`](gtfs-errors.md) | the errors of the GTFS feeds |

## Install

peabiru needs Python 3.9 or later; its only required dependency is
[pandas](https://pandas.pydata.org). Install
[geopandas](https://geopandas.org) as well to pass points as a
`GeoDataFrame`.

```sh
pip install peabiru
pip install "peabiru[geo]"     # with geopandas
```

Wheels are built for Linux with glibc (x86_64 and aarch64), macOS (arm64
and x86_64) and Windows (x64). On Linux with musl (Alpine) and on Windows on
Arm, pip builds the package from the source distribution, which needs a Rust
toolchain (rustc 1.81 or later).

From a clone of the repository, with a Rust toolchain and
[maturin](https://www.maturin.rs):

```sh
cd python
maturin develop --uv --release
```

## Get started

peabiru ships a small network for examples and tests: the streets around
Avenida Paulista, in Sao Paulo, with the frequency-based GTFS feed of
SPTrans. Build a network
from its directory:

```python
import peabiru

network = peabiru.build_network(peabiru.sample_data_path(), n_threads=2)
print(network.info())
```

```text
{'vertices': 2609, 'edges': 5518, 'elevation': 'NONE', 'street_names': False, 'car_hierarchy': False, 'car_only': False, 'road_features': False, 'feeds': ['spo_gtfs'], 'stops': 654, 'patterns': 36, 'services': 6, 'frequencies': True}
```

`print(network)` shows the same summary, with the data path.

The network lives in memory and is reused by every routing call. Building
is most of the waiting with a large network:
[`save_network()`][peabiru.save_network] writes a network to a file, and
[`load_network()`][peabiru.load_network] reads it back, in this or another
session, in a fraction of the time of building it and with the same
results.

```python
import os
import tempfile

path = os.path.join(tempfile.mkdtemp(), "spo.network")
peabiru.save_network(network, path)
network = peabiru.load_network(path)
print(network.info()["stops"])
```

```text
654
```

The file is in a format of peabiru's own, which the R and JavaScript
packages read too. A release of peabiru may change the format; a file of
another version is then refused with an error that says so, and the
network is built again from the `.pbf` and GTFS files. A network can also
be pickled, which is how it reaches the workers of a `multiprocessing`
pool: the pickle holds the bytes of the saved network.

`build_network(data_path, cache=True)` does this for you: it keeps the
network in the file `peabiru.network` of `data_path` and reads it from
there on the next call, as long as the data files and the options are the
same (a file that changed, or a cache written by another version of
peabiru, makes it build the network again and replace the cache). The
examples here do not use it, since the sample data of the package is not
to be written to; for your own data directory it is the simplest way to
skip the build.

Origins and
destinations are `pandas.DataFrame`s with columns `id`, `lon` and `lat` (in
WGS 84); the sample comes with 27 points of a hexagonal grid:

```python
points = peabiru.sample_points()
print(points.head())
```

```text
                id        lon        lat  population  schools  jobs  healthcare
0  89a8100c00fffff -46.628965 -23.556312        3648        0   153           0
1  89a8100c007ffff -46.632067 -23.557703        3936        0   551           0
2  89a8100c077ffff -46.628874 -23.553245        6514        1  1124           0
3  89a8100c03bffff -46.631976 -23.554637        3670        0  7112           0
4  89a8100c033ffff -46.635078 -23.556029         893        0  3298           0
```

Walking times between all of them:

```python
ttm = peabiru.travel_time_matrix(network, points, points, mode="WALK", n_threads=2)
print(ttm.head())
print(len(ttm), "pairs")
```

```text
           from_id            to_id  travel_time_p50
0  89a8100c00fffff  89a8100c00fffff                0
1  89a8100c00fffff  89a8100c007ffff                7
2  89a8100c00fffff  89a8100c077ffff               10
3  89a8100c00fffff  89a8100c03bffff                8
4  89a8100c00fffff  89a8100c033ffff               13
729 pairs
```

By public transport, leaving at 14:00 on a Monday and over a 10-minute
window of departure times, the 25th, 50th and 75th percentiles of the travel
time. The sample feed is frequency-based, so the departures are drawn at
random: give a `seed` to make the result reproducible.

```python
import datetime as dt

ttm = peabiru.travel_time_matrix(
    network, points, points,
    mode=["WALK", "TRANSIT"],
    departure_datetime=dt.datetime(2019, 5, 13, 14, 0),
    percentiles=[25, 50, 75],
    seed=42,
    n_threads=2,
)
print(ttm.iloc[20:25].to_string())
```

```text
            from_id            to_id  travel_time_p25  travel_time_p50  travel_time_p75
20  89a8100c00fffff  89a8100c153ffff               31               32               33
21  89a8100c00fffff  89a8100c38fffff               27               28               29
22  89a8100c00fffff  89a8100c387ffff               21               21               22
23  89a8100c00fffff  89a8100c14bffff               29               29               30
24  89a8100c00fffff  89a8100c143ffff               28               29               29
```

And the number of jobs reachable within 15 and 30 minutes:

```python
access = peabiru.accessibility(
    network, points, points,
    opportunities_colnames="jobs",
    mode=["WALK", "TRANSIT"],
    departure_datetime=dt.datetime(2019, 5, 13, 14, 0),
    cutoffs=[15, 30],
    seed=42,
    n_threads=2,
)
print(access.head())
```

```text
                id opportunity  percentile  cutoff  accessibility
0  89a8100c00fffff        jobs          50      15        12452.0
1  89a8100c00fffff        jobs          50      30        95249.0
2  89a8100c007ffff        jobs          50      15        13914.0
3  89a8100c007ffff        jobs          50      30       110282.0
4  89a8100c077ffff        jobs          50      15        13099.0
```

## What peabiru refuses

A request peabiru does not support is an error that says so, never
silently ignored: a fare structure that names a fare calculator (a `type`)
instead of fare rules, expanded or arrival matrices by a street
mode alone and `pareto_frontier()` with `output_dir` raise
[`UnsupportedError`](reference.md#peabiru.UnsupportedError); some elevation
rasters, more than one `.pbf` file and a few itinerary pairs are errors too.
The guides say where each of them applies.

## Sample data

The sample network in `peabiru.sample_data_path()` is cut from the Sao Paulo
sample data of the r5r project. `spo_osm.pbf` contains map data &copy;
OpenStreetMap contributors, available under the
[Open Database License](https://www.openstreetmap.org/copyright);
`spo_gtfs.zip` is a GTFS feed of SPTrans, without `shapes.txt`.
