# Fares

peabiru computes transit fares from a *fare structure*, which
describes how much each ride costs and which transfers are discounted, and
the routing functions take it as `fare_structure`. With one, public
transport is routed with the multi-criteria router (McRAPTOR), which keeps
at each stop the trips that are faster or cheaper than the others.

The examples use the sample data of Porto Alegre from the r5r project, with
its fare structure, downloaded once into the temporary
directory (about 2 MB); its GTFS feeds only have service in the afternoon,
hence the 14:00 departure.

```python
import datetime as dt
import tempfile
import urllib.request
from pathlib import Path

import pandas as pd

import peabiru

poa = Path(tempfile.gettempdir()) / "peabiru-poa"
poa.mkdir(exist_ok=True)
url = "https://raw.githubusercontent.com/ipea/r5r/v2.5.0/r-package/inst/extdata/poa/"
for name in ["poa_osm.pbf", "poa_eptc.zip", "poa_trensurb.zip", "poa_hexgrid.csv"]:
    if not (poa / name).exists():
        urllib.request.urlretrieve(url + name, poa / name)
fares_zip = Path(tempfile.gettempdir()) / "peabiru-fares_poa.zip"
if not fares_zip.exists():
    urllib.request.urlretrieve(url + "fares/fares_poa.zip", fares_zip)

network = peabiru.build_network(poa)
points = pd.read_csv(poa / "poa_hexgrid.csv")
departure = dt.datetime(2019, 5, 13, 14, 0)
```

## The fare structure

[`setup_fare_structure()`][peabiru.setup_fare_structure] builds one where
every route, fare type and transfer costs the same; edit it to follow the
fare rules of the city. [`read_fare_structure()`][peabiru.read_fare_structure]
reads one written by
[`write_fare_structure()`][peabiru.write_fare_structure], here or in the R
package.

```python
fares = peabiru.read_fare_structure(fares_zip)
print(fares["fares_per_type"])
print(fares["fares_per_transfer"])
print(fares["max_discounted_transfers"], fares["transfer_time_allowance"], fares["fare_cap"])
```

```text
   type  unlimited_transfers  allow_same_route_transfer  use_route_fare  fare
0   BUS                False                      False           False   4.8
1  RAIL                 True                      False           False   4.5
  first_leg second_leg  fare
0       BUS        BUS  7.20
1      RAIL        BUS  8.37
2       BUS       RAIL  8.37
1 60 inf
```

A bus ride costs 4.80 and a train ride 4.50; two buses within 60 minutes
cost 7.20 together, a bus and a train 8.37; one discounted transfer per
trip; the trains have unlimited transfers between them. Every GTFS route
gets its fare type in `fares_per_route` (matched by `agency_id` and
`route_id`); a route missing from it is an error.

## Travel times within a budget

`max_fare` keeps, for each pair, the fastest trip that costs no more than
it:

```python
o, d = points.iloc[:20], points.iloc[:200]
args = dict(mode=["WALK", "TRANSIT"], departure_datetime=departure,
            fare_structure=fares, draws_per_minute=1, n_threads=2)
cheap = peabiru.travel_time_matrix(network, o, d, max_fare=4.8, **args)
any_fare = peabiru.travel_time_matrix(network, o, d, **args)
both = cheap.merge(any_fare, on=["from_id", "to_id"], suffixes=("_4.8", "_any"))
print(both[["travel_time_p50_4.8", "travel_time_p50_any"]].mean().round(1).to_string())
```

```text
travel_time_p50_4.8    61.2
travel_time_p50_any    52.2
```

With fares, McRAPTOR samples `time_window * draws_per_minute` departure
times in the window instead of routing at every minute; the
combinations its sampler cannot meet (exactly 200 draws, or too many for
the window) are errors.

## Frequency-based trips

The feeds of Porto Alegre are timetables. On a network whose GTFS gives
trips by frequency (`frequencies.txt`), such as the sample of São Paulo
that ships with the package, the functions that count fares in the travel
times ([`travel_time_matrix()`][peabiru.travel_time_matrix],
[`accessibility()`][peabiru.accessibility] and
[`pareto_frontier()`][peabiru.pareto_frontier] with a fare structure) board
a frequency-based trip only in the last period it has in the day, its last
row in `frequencies.txt`; before that period it is not ridden. The travel
times are then those of the timetabled trips alone, and where no
timetabled trip runs, as in that sample, the times by the street mode. The
call warns once with
[`FareFrequencyWarning`][peabiru.FareFrequencyWarning], and the result is
the same with or without the warning:

```python
import warnings

spo = peabiru.build_network(peabiru.sample_data_path(), n_threads=2)
spo_points = peabiru.sample_points()
spo_fares = peabiru.setup_fare_structure(spo, base_fare=4.4)
spo_args = dict(departure_datetime=dt.datetime(2019, 5, 13, 14, 0), seed=42, n_threads=2)

with warnings.catch_warnings(record=True) as caught:
    warnings.simplefilter("always")
    with_fares = peabiru.travel_time_matrix(
        spo, spo_points, spo_points, mode=["WALK", "TRANSIT"],
        fare_structure=spo_fares, **spo_args,
    )
print([w.category.__name__ for w in caught])
on_foot = peabiru.travel_time_matrix(spo, spo_points, spo_points, mode="WALK", **spo_args)
no_fares = peabiru.travel_time_matrix(
    spo, spo_points, spo_points, mode=["WALK", "TRANSIT"], **spo_args,
)
print(with_fares.equals(on_foot), no_fares.equals(on_foot))
```

```text
['FareFrequencyWarning']
True False
```

To silence it:
`warnings.simplefilter("ignore", peabiru.FareFrequencyWarning)`. To count
fares on such a network, use
[`detailed_itineraries()`][peabiru.detailed_itineraries] or
[`trip_options()`][peabiru.trip_options], which ride frequency-based trips
at their expected times, or convert the frequencies of the feed to
timetabled trips before building the network.

## The Pareto frontier

[`pareto_frontier()`][peabiru.pareto_frontier] gives, for each pair, the
travel time at each fare cutoff where it changes: the trade-off between
time and money.

```python
pf = peabiru.pareto_frontier(
    network, points.iloc[:1], points.iloc[:200], departure_datetime=departure,
    fare_structure=fares, fare_cutoffs=[4.5, 4.8, 8.37, 9.6], n_threads=2,
)
print(pf[pf["to_id"] == pf["to_id"].iloc[3]].to_string())
```

```text
           from_id            to_id  percentile  travel_time  monetary_cost
2  89a901291abffff  89a901295b7ffff          50           54           4.50
3  89a901291abffff  89a901295b7ffff          50           53           4.80
4  89a901291abffff  89a901295b7ffff          50           45           8.37
```

`monetary_cost` is the cutoff as the router reads it, a 32-bit float (4.8 is
4.800000190734863).

## Alternative itineraries and their fares

With `shortest_path=False`, [`detailed_itineraries()`][peabiru.detailed_itineraries]
returns the alternatives McRAPTOR finds, one per sequence of routes; with a
fare structure, each comes with its fare (`total_fare`) and the fare paid by
the end of each leg (`cumulative_fare`):

```python
trips = peabiru.detailed_itineraries(
    network, points.iloc[[0]], points.iloc[[120]], mode=["WALK", "TRANSIT"],
    departure_datetime=departure, fare_structure=fares, shortest_path=False,
    drop_geometry=True,
)
print(trips[["option", "total_duration", "total_fare", "segment", "mode",
             "cumulative_fare", "route"]].to_string())
```

```text
    option  total_duration  total_fare  segment  mode  cumulative_fare route
0        1            64.6         4.8        1  WALK              0.0      
1        1            64.6         4.8        2   BUS              4.8   375
2        1            64.6         4.8        3  WALK              4.8      
3        2            71.3         4.8        1  WALK              0.0      
4        2            71.3         4.8        2   BUS              4.8   394
5        2            71.3         4.8        3  WALK              4.8      
6        3            49.2         7.2        1  WALK              0.0      
7        3            49.2         7.2        2   BUS              4.8    T4
8        3            49.2         7.2        3  WALK              4.8      
9        3            49.2         7.2        4   BUS              7.2    T2
10       3            49.2         7.2        5  WALK              7.2
```

With a fare structure `suboptimal_minutes` must be 0; without one, it
keeps more alternatives (see
[Detailed itineraries](itineraries.md#alternatives)).

## Trip options

To see every trip worth considering between two points, faster or cheaper, with fewer transfers or less walking, and not only the fastest one, see [`trip_options()`][peabiru.trip_options], peabiru's own multi-criteria planner: [Trip options](trip-options.md).
