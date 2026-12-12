# Loading demand on public transport

[`assign_demand()`][peabiru.assign_demand] takes a table of demand, trips
between pairs of points in a period, and loads it on the public transport
of a network: how many passengers each trip pattern carries between
consecutive stops, how many board, alight and transfer at each stop, the
totals of each route, and what became of the demand of each pair.

## What is loaded

The trips of a pair are spread evenly over the departure minutes of the
time window, and the trips of a minute all take the fastest trip that
leaves at that minute: the trip
[`expanded_travel_time_matrix()`][peabiru.expanded_travel_time_matrix]
reports for it. It is an all-or-nothing assignment per departure minute,
and three things it leaves out matter when reading its loads:

- Vehicles have no capacity. A segment is loaded with every passenger
  whose fastest trip rides it, however many.
- Travel times do not change with the loads: no crowding, no queue to
  board.
- The passengers of a pair are not divided among lines that would serve
  them about as well. Two lines share the demand of a pair only as far as
  each is the fastest at some departure minute, so of two lines along the
  same street the loads can sit on one.

Where the fastest trip of a minute rides no vehicle (walking all the way
is as fast or faster), the trips of that minute are `direct` and load
nothing; where there is no trip within the limits (`max_trip_duration`,
`max_walk_time`, `max_rides`), they are `unassigned`.

On a network with frequency-based trips (`frequencies.txt`), as the
sample of São Paulo used here, nothing is drawn at random: a vehicle is
boarded after its expected wait, half a headway, as in
[`trip_options()`](trip-options.md), so the result is the same every
time.

## An example

The demand is a table with `from_id`, `to_id` and `trips`; the ids are
those of the points. Here, from every sample point to every other, as
many trips as a made-up rule gives:

```python
import datetime as dt

import numpy as np
import pandas as pd
import peabiru

network = peabiru.build_network(peabiru.sample_data_path(), n_threads=2)
points = peabiru.sample_points()

ids = points["id"].to_numpy()
f, t = np.meshgrid(np.arange(len(ids)), np.arange(len(ids)), indexing="ij")
keep = f != t
demand = pd.DataFrame({
    "from_id": ids[f[keep]],
    "to_id": ids[t[keep]],
    "trips": 5.0 + (f[keep] * 7 + t[keep] * 3) % 20,
})

result = peabiru.assign_demand(
    network, demand, points, points,
    departure_datetime=dt.datetime(2019, 5, 13, 14, 0),
    time_window=60,
    n_threads=2,
)
print(list(result))
```

```text
['segments', 'stops', 'routes', 'pairs']
```

The table of pairs has one row per row of the demand, and tells what
became of it. `travel_time`, `rides`, `wait_time`, `walk_time` and
`ride_time` are means over the assigned trips, in minutes:

```python
pairs = result["pairs"]
print(pairs[["trips", "assigned", "direct", "unassigned"]].sum().round(1).to_string())
print(pairs[pairs["assigned"] > 0].drop(columns=["from_id", "to_id"]).head(3).round(2).to_string())
```

```text
trips         10290.0
assigned       4143.2
direct         6146.8
unassigned        0.0
    trips  assigned  direct  unassigned  travel_time  rides  wait_time  walk_time  ride_time
12   24.0     23.20    0.80         0.0        21.95   1.00       2.00      18.08       1.87
17   19.0     18.68    0.32         0.0        26.95   1.00       2.01      21.20       3.73
18   22.0     21.63    0.37         0.0        27.69   1.95       4.41      18.35       4.94
```

## Loads along a line

The table of segments has one row per trip pattern and pair of
consecutive stops with passengers. `pattern` and `stop_sequence` are those
of the table `"pattern_stops"` of
[`transit_patterns()`](network-inspection.md#trip-patterns-and-timetables),
so joining the two gives the load along a pattern, stop by stop, with the
segments nobody rides as well. For the pattern with the most
passenger-segments:

```python
segments = result["segments"]
busiest = segments.groupby("pattern")["load"].sum().idxmax()

stops = peabiru.transit_patterns(network)["pattern_stops"]
line = stops[stops["pattern"] == busiest].merge(
    segments[["pattern", "stop_sequence", "load"]],
    on=["pattern", "stop_sequence"], how="left",
).fillna({"load": 0.0})
print(line[["pattern", "stop_sequence", "stop_id", "load"]].iloc[8:14].round(1).to_string())
```

```text
    pattern  stop_sequence         stop_id   load
8        27              9  spo_gtfs:18872    5.6
9        27             10  spo_gtfs:18870  788.6
10       27             11  spo_gtfs:19000  818.9
11       27             12  spo_gtfs:18868  166.1
12       27             13  spo_gtfs:18863    0.0
13       27             14  spo_gtfs:18862    0.0
```

The load of a row is that of the segment that starts at its stop and ends
at the next one, so the last stop of a pattern has none. It is the
passengers of the whole time window, all the vehicles of the pattern
together: divide by the departures of the pattern in the window (from
[`transit_supply()`](network-inspection.md#supply-by-route-and-time-band))
for a mean load per vehicle.

## Stops and routes

```python
stops = result["stops"].sort_values("boardings", ascending=False)
print(stops.head(3).round(1).to_string())
routes = result["routes"].sort_values("boardings", ascending=False)
print(routes[["route_id", "direction_id", "boardings", "passenger_hours", "max_load"]]
      .head(3).round(1).to_string())
```

```text
          stop_id  boardings  alightings  transfers_in  first_boardings
5  spo_gtfs:18870      783.0       758.1           0.0            783.0
4  spo_gtfs:18869      736.2       701.4         281.1            455.2
8  spo_gtfs:19000      716.4       716.5         285.4            431.0
   route_id  direction_id  boardings  passenger_hours  max_load
3  METRÔ L1             1     1172.0             55.4     818.9
2  METRÔ L1             0     1121.5             53.2     788.4
5  METRÔ L3             1      999.3             71.3     782.6
```

`transfers_in` are the boardings that follow another ride and
`first_boardings` those that start a trip. `max_load` is the largest load
of the route and direction between two consecutive stops, its patterns
added up where they run between the same two stops, and
`max_load_from_stop_id` and `max_load_to_stop_id` say where.
`passenger_km` needs the length of the segments (`shape_dist` of
`"pattern_stops"`), and is missing where a pattern with passengers has
none.

The tables add up, to the rounding of sums of floating-point numbers:

```python
total = pairs["assigned"].sum()
print(abs(result["stops"]["first_boardings"].sum() - total) < 1e-6,
      abs(result["stops"]["boardings"].sum() - result["routes"]["boardings"].sum()) < 1e-6,
      (pairs["assigned"] + pairs["direct"] + pairs["unassigned"] - pairs["trips"]).abs().max() < 1e-6)
```

```text
True True True
```

## Size and time

Each origin is searched once for all its destinations, so the time grows
with the number of origins that have demand, not with the number of
pairs, and the tables are the same whatever `n_threads`. Origins and
destinations can be the same table of zones; points without demand cost
nothing.
