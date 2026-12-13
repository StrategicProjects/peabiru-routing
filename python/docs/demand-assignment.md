# Loading demand on public transport

[`assign_demand()`][peabiru.assign_demand] takes a table of demand, trips
between pairs of points in a period, and loads it on the public transport
of a network: how many passengers each trip pattern carries between
consecutive stops, how many board, alight and transfer at each stop, the
totals of each route, and what became of the demand of each pair.

## What is loaded

There are two methods; this section and the next ones are about the
default, `method="shortest"`, and [the other](#two-methods) comes after.
The trips of a pair are spread evenly over the departure minutes of the
time window, and the trips of a minute all take the fastest trip that
leaves at that minute: the trip
[`expanded_travel_time_matrix()`][peabiru.expanded_travel_time_matrix]
reports for it. It is an all-or-nothing assignment per departure minute,
and three things it leaves out matter when reading its loads:

- Vehicles have no capacity in where the demand goes. A segment is
  loaded with every passenger whose fastest trip rides it, however many;
  with `capacity`, the tables also say where the loads exceed what the
  vehicles carry ([below](#load-against-capacity)), without moving anyone,
  and with `capacity_limit=True` those who do not fit are left at the stop
  ([capacity as a limit](#capacity-as-a-limit)).
- Travel times do not change with the loads: no crowding (beyond the
  waits of those left at a full vehicle with `capacity_limit=True`).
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

## The load of each trip

The segments add up all the vehicles of a pattern in the window. To see
which vehicle runs full, ask for the table `"trips"` with `by_trip=True`
(method `"shortest"` only): one row per trip and segment with passengers.

```python
by_trip = peabiru.assign_demand(
    network, demand, points, points,
    departure_datetime=dt.datetime(2019, 5, 13, 14, 0),
    time_window=60,
    by_trip=True,
    n_threads=2,
)
trips = by_trip["trips"]
print(trips.sort_values("load", ascending=False)
      [["route_id", "trip_id", "frequency_start", "from_stop_id", "to_stop_id", "load"]]
      .head(4).round(1).to_string())
```

```text
    route_id     trip_id  frequency_start    from_stop_id      to_stop_id   load
37  METRÔ L1  METRÔ L1-1            50400  spo_gtfs:19000  spo_gtfs:18868  726.6
36  METRÔ L1  METRÔ L1-1            50400  spo_gtfs:18870  spo_gtfs:19000  684.1
30  METRÔ L1  METRÔ L1-0            50400  spo_gtfs:18868  spo_gtfs:19000  680.1
31  METRÔ L1  METRÔ L1-0            50400  spo_gtfs:19000  spo_gtfs:18870  643.0
```

On a timetable, each row is one vehicle: `departure` is its time at
`from_stop_id` (as in the table `"stop_times"` of `transit_patterns()`,
to which the rows join by `pattern`, `trip_id` and `stop_sequence`) and
`load` the passengers it carries to the next stop. The trips of the São
Paulo sample all run by frequency: such a trip is a template that
vehicles repeat during each period of `frequencies.txt`, boarded at its
expected time rather than on a given vehicle, so its rows are per period
(`frequency_start`), all the vehicles of the period that the trips of the
window ride together, and `departure` counts from the start of each
vehicle. The load per vehicle of such a trip is not known.

The other four tables are the same with and without `by_trip`, and the
trips add up to the segments:

```python
per_segment = trips.groupby(["pattern", "stop_sequence"])["load"].sum()
print(np.abs(per_segment.to_numpy() - result["segments"]["load"].to_numpy()).max() < 1e-6)
```

```text
True
```

## Two methods

What was loaded above is `method="shortest"`, the default: the timetable
decides. The other method, `method="frequency_share"`, reads the service
of the time window as lines with frequencies, and a traveller follows a
strategy instead of a trip (Spiess and Florian, 1989):

- Each trip pattern with departures in the window is a line. Its frequency
  is the number of its trips that leave their first stop in the window
  (as [`transit_supply()`](network-inspection.md#supply-by-route-and-time-band) counts them) over the length of the window; its
  times between stops are the means of those of these trips. A trip of
  `frequencies.txt` counts, for each of its periods, the part of the
  period inside the window over its headway.
- At a stop, a traveller boards the first vehicle to come of a set of
  attractive lines, the set that makes the expected time to the
  destination least. The fastest line from the stop is always in it;
  another is when riding it takes less than the expected time, wait
  included, of the better ones together. The wait is 60 s, as at every
  boarding of the other method, plus `wait_factor` times the headway of
  the lines of the set together (0.5 by default: half of it, vehicles
  evenly spaced; 1 for vehicles that come at random).
- The passengers at a stop are shared among its attractive lines in
  proportion to their frequencies.
- The streets, the walks between stops and the limits (`max_walk_time`,
  `max_rides`, at most 8 here) are those of the other method.
  `max_trip_duration` limits the expected time of the pair.

All the trips of a pair follow one strategy, so in the table of pairs a
pair is whole in `assigned`, in `direct` (the access mode all the way
takes no longer than the expected time of the best strategy) or in
`unassigned`, and its times and rides are expected values: a pair whose
strategy rides one vehicle half of the time and two the other half has
1.5 `rides`.

The same demand by both methods, route by route:

```python
shared = peabiru.assign_demand(
    network, demand, points, points,
    method="frequency_share",
    departure_datetime=dt.datetime(2019, 5, 13, 14, 0),
    time_window=60,
    n_threads=2,
)
outcome = ["assigned", "direct", "unassigned"]
print(pd.DataFrame({"shortest": pairs[outcome].sum(),
                    "frequency_share": shared["pairs"][outcome].sum()}).T.round(1).to_string())

columns = ["route_id", "direction_id", "boardings", "max_load"]
both = result["routes"][columns].merge(
    shared["routes"][columns], on=["route_id", "direction_id"], how="outer",
    suffixes=("_shortest", "_share"))
print(both.sort_values("boardings_share", ascending=False).round(1).to_string(index=False))
```

```text
                 assigned  direct  unassigned
shortest           4143.2  6146.8         0.0
frequency_share    4184.0  6106.0         0.0
route_id  direction_id  boardings_shortest  max_load_shortest  boardings_share  max_load_share
METRÔ L1             1              1172.0              818.9           1178.0           822.0
METRÔ L1             0              1121.5              788.4           1136.0           799.0
METRÔ L3             1               999.3              782.6           1026.0           796.0
METRÔ L3             0               848.6              681.1            856.0           685.0
 2002-10             0               513.2              408.7            518.6           421.0
 2161-10             0                60.8               60.8             56.0            56.0
 5290-10             0                 NaN                NaN              6.4             6.4
METRÔ L4             0                 1.8                1.8              NaN             NaN
```

On this sample the two agree closely, as they should: its trips are
frequency-based, which both methods board after the same expected wait,
and almost every pair of stops is served by one line. They part where
lines run in parallel, and for two reasons that pull apart:

- with `"shortest"`, a traveller knows the timetable and takes, at each
  departure minute, the trip that arrives first, so every line that is
  the fastest at some minute gets the demand of that minute, a slow line
  included when it happens to leave next;
- with `"frequency_share"`, a traveller knows only how often each line
  passes, takes the first vehicle of the attractive lines, and never a
  line whose ride is longer than the expected time of the others; among
  the attractive ones the demand follows the frequencies, whichever
  would have arrived first.

## Which method

`"shortest"` suits a service with few departures, which travellers look
up before leaving, and transfers that are timed: it loads each departure
minute on the trip the timetable gives, and its times are those of
[`expanded_travel_time_matrix()`][peabiru.expanded_travel_time_matrix]. `"frequency_share"` suits frequent lines that run in
parallel, where travellers go to the stop and take what comes first; it
depends on the timetable only through the number of departures of each
pattern in the window and their mean times. What it loses is the
timetable itself: a line with
two departures in an hour is a line every 30 minutes whenever they leave,
a connection that the timetable holds is a wait of half a headway like
any other, and a trip that left its first stop before the window does
not count, even if it passes later.

Neither method moves passengers for capacity on its own: vehicles are never
full and travel times do not change with the loads. `capacity` reports the
load against what the vehicles carry, for both methods
([next](#load-against-capacity)); with `"shortest"`, `capacity_limit=True`
also leaves at the stop those who do not fit.

Reference: Spiess, H. and Florian, M. (1989). Optimal strategies: a new
assignment model for transit networks. *Transportation Research Part B:
Methodological*, 23(2), 83-102.
[doi:10.1016/0191-2615(89)90034-9](https://doi.org/10.1016/0191-2615(89)90034-9)

## Load against capacity

`capacity` gives the passengers a vehicle carries: one number for every
route, or a table with `capacity` and either `route_id` (and maybe
`direction_id`: 0 or 1, missing for both directions) or `mode` (`"BUS"`,
`"SUBWAY"`, `"RAIL"`...). A row of a route and direction comes before one
of the route, which comes before one of its mode. With it, `segments` and
`trips` end with `capacity` and `load_factor`, and `routes` with
`max_load_factor` and the two stops where it is; `stops` and `pairs` do
not change, nor do the other columns.

Where the demand goes does not change either: the loads are what
travellers would choose with room for all, and a `load_factor` above 1
says where they would not fit. Nobody is left at the stop, sent to
another line or slowed down by a full vehicle, unless the capacity is a
limit ([below](#capacity-as-a-limit)).

```python
capacity = pd.DataFrame({
    "route_id": [None, None],
    "mode": ["SUBWAY", "BUS"],
    "capacity": [1200.0, 80.0],
})
loaded = peabiru.assign_demand(
    network, demand, points, points,
    departure_datetime=dt.datetime(2019, 5, 13, 14, 0),
    time_window=60,
    by_trip=True,
    capacity=capacity,
    n_threads=2,
)
routes = loaded["routes"].sort_values("max_load_factor", ascending=False, kind="stable")
print(routes[["route_id", "direction_id", "max_load", "max_load_factor",
              "max_load_factor_from_stop_id", "max_load_factor_to_stop_id"]]
      .head(3).round(2).to_string())
trips = loaded["trips"].sort_values("load_factor", ascending=False, kind="stable")
print(trips[["route_id", "frequency_start", "from_stop_id", "load", "capacity", "load_factor"]]
      .head(3).round(2).to_string())
```

```text
   route_id  direction_id  max_load  max_load_factor max_load_factor_from_stop_id max_load_factor_to_stop_id
0   2002-10             0    408.73             0.46             spo_gtfs:6714596           spo_gtfs:8010197
1   2161-10             0     60.80             0.13             spo_gtfs:8000224           spo_gtfs:8010212
5  METRÔ L3             1    782.65             0.02               spo_gtfs:18869             spo_gtfs:18867
   route_id  frequency_start      from_stop_id    load  capacity  load_factor
10  2002-10            50400  spo_gtfs:6714596  231.58     480.0         0.48
1   2002-10            46800  spo_gtfs:6714596  177.15     400.0         0.44
22  2161-10            46800  spo_gtfs:8000224   42.20     320.0         0.13
```

`load_factor` is `load / capacity`, and `capacity` is the vehicle's
capacity times the vehicles that the load is spread over:

- With `"shortest"`, on a segment: the vehicles of the pattern that leave
  its first stop between the first and the last vehicle with passengers
  there, those in between without passengers included. A row of `trips`
  of a timetable is one vehicle. The vehicles of a period of a
  frequency-based trip are one per headway from the start of the period,
  and a passenger boarded at an expected time is on the vehicle of the
  headway its departure falls in: the period counts its vehicles from the
  first to the last with passengers there, those in between included, a
  whole number of them (above, the 6 vehicles of 80 passengers, 480 in
  all, of the period from 14:00 of `2002-10` at `spo_gtfs:6714596`).
- With `"frequency_share"`, on every segment of a pattern: its departures
  in the window, as its frequency counts them.
- `max_load_factor` is the largest, over the pairs of consecutive stops
  of the route and direction, of the load of its patterns there over
  their capacity there.

A route without a capacity (a table that leaves it out) has the new
columns missing, never zero, and so does a segment whose vehicles include
one without. The table's `route_id` must be routes of the network; a
capacity must be a positive number.

### Capacity as a limit

With `capacity_limit=True` (method `"shortest"`), a vehicle takes no more
than its capacity. The trips are first loaded as above; the vehicles are
then followed in time order. At each departure from a stop, the
passengers on board keep their places, and the room left goes to those
who want to board in the order they reached the stop (those who reached
it at the same moment share it in proportion to their number). Those left
behind go on from that stop at that moment by the fastest trip the
timetable then offers, never on a vehicle that refused them: a later
vehicle of the same line, another line (with a walk to another stop if
need be), or a walk to the destination, with at most `max_rides`
vehicles in the whole trip. They do not foresee crowding and can be
refused again. Those who cannot arrive within `max_trip_duration` of
their departure are `not_served`; the rides they made stay in the loads.

A trip of a timetable is one vehicle. The vehicles of a period of a
frequency-based trip are counted one per headway from the start of the
period: a passenger boarded at an expected time is on the vehicle of the
headway the departure falls in, a boarding there is decided at its own
moment, when the vehicle has room on every segment of the ride, and the
next vehicle of the line comes a headway later. Vehicles without a
capacity take everyone.

`segments`, `stops`, `routes` and `trips` end with `denied_boardings`,
the boardings refused for lack of room (a traveller refused twice counts
twice), and `denied_travellers`, the travellers refused there, each
counted once however many vehicles refused it: at the boarding of the
segment, at the stop, by the vehicles of the route and direction, by the
trip (the vehicles of the period) at `from_stop_id`. It is at most
`denied_boardings`, and equal where nobody was refused twice. A traveller
refused at two stops counts at both stops and once in `pairs`: over the
stops, `denied_travellers` adds up to the `denied` of `pairs` plus, for
each traveller, the stops after the first where it was refused. `pairs`
end with `denied` (the trips refused at least once),
`not_served` (part of `assigned`) and `extra_time`, the mean minutes the
trips served took beyond their trip without the limit. The five times of
`pairs` are then means over the trips served, as travelled. Here with
smaller vehicles, so that some are full:

```python
small = pd.DataFrame({
    "route_id": [None, None],
    "mode": ["SUBWAY", "BUS"],
    "capacity": [300.0, 20.0],
})
limited = peabiru.assign_demand(
    network, demand, points, points,
    departure_datetime=dt.datetime(2019, 5, 13, 14, 0),
    time_window=60,
    capacity=small,
    capacity_limit=True,
    n_threads=2,
)
stops = limited["stops"].sort_values(["denied_boardings", "stop_id"],
                                     ascending=[False, True], kind="stable")
print(stops[["stop_id", "boardings", "denied_boardings", "denied_travellers"]]
      .head(3).round(2).to_string())
pairs = limited["pairs"]
hit = pairs[pairs["denied"] > 0]
print(f"{hit['denied'].sum():.1f} of {pairs['assigned'].sum():.1f} trips refused at least once, "
      f"{pairs['not_served'].sum():.1f} not served")
print(hit["extra_time"].describe().round(1).to_string())
```

```text
               stop_id  boardings  denied_boardings  denied_travellers
16    spo_gtfs:6714596     162.74            614.65             254.98
14  spo_gtfs:670016667      99.67             45.07              34.67
0       spo_gtfs:18863     162.12              0.00               0.00
289.7 of 4143.2 trips refused at least once, 0.0 not served
count    33.0
mean      8.0
std       5.9
min       0.0
25%       1.8
50%       8.1
75%      10.6
max      24.1
```

When nobody is refused the tables are those without the limit, the new
columns at 0 (the vehicles of frequency periods are counted the same way
with and without the limit). Otherwise they are added up again from
the trips, so the loads of pairs never refused can differ from those
without the limit in the last digits. Every boarding comes after the
moment it is decided, so one pass in time order gives the result, whatever
`n_threads`; the time grows with the travellers refused, each of whom is
routed again.

## Size and time

Each origin is searched once for all its destinations, so the time grows
with the number of origins that have demand, not with the number of
pairs, and the tables are the same whatever `n_threads`. Origins and
destinations can be the same table of zones; points without demand cost
nothing. With `method="frequency_share"` each destination is worked out
once for all its origins, so the time grows with the number of
destinations that have demand.
