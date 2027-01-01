# Detailed itineraries

[`detailed_itineraries()`][peabiru.detailed_itineraries] gives the legs of
each trip between pairs of origins and destinations: walking, cycling or
driving, and each public transport ride, with its duration, waiting time,
distance, route and line.

The examples use the sample data of Porto Alegre from the r5r project, downloaded
once into the temporary directory (about 2 MB); its GTFS feeds only have
service in the afternoon, hence the 14:00 departure.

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
for name in ["poa_osm.pbf", "poa_eptc.zip", "poa_trensurb.zip", "poa_points_of_interest.csv"]:
    if not (poa / name).exists():
        urllib.request.urlretrieve(url + name, poa / name)

network = peabiru.build_network(poa)  # a .pbf and GTFS .zip files
points = pd.read_csv(poa / "poa_points_of_interest.csv")  # id, lat, lon

trips = peabiru.detailed_itineraries(
    network, points.iloc[:3], points.iloc[3:6],
    mode=["WALK", "TRANSIT"],
    departure_datetime=dt.datetime(2019, 5, 13, 14, 0),
)
print(trips.drop(columns=["from_lat", "from_lon", "to_lat", "to_lon", "geometry"]).to_string())
```

```text
               from_id                to_id  option departure_time  total_duration  total_distance  segment  mode  segment_duration  wait  distance route
0        public_market  santa_casa_hospital       1       14:00:00            13.7             826        1  WALK              13.7   0.0       826      
1  bus_central_station             townhall       1       14:06:00            10.9            1799        1  WALK               3.6   0.0       213      
2  bus_central_station             townhall       1       14:06:00            10.9            1799        2   BUS               4.0   1.4      1475  2441
3  bus_central_station             townhall       1       14:06:00            10.9            1799        3  WALK               1.9   0.0       111      
4     gasometer_museum      piratini_palace       1       14:01:00            12.6            1410        1  WALK               4.1   0.0       241      
5     gasometer_museum      piratini_palace       1       14:01:00            12.6            1410        2   BUS               4.1   1.6      1001    C1
6     gasometer_museum      piratini_palace       1       14:01:00            12.6            1410        3  WALK               2.8   0.0       168
```

Origins and destinations are paired row by row (a single origin or
destination is repeated to match the other); `all_to_all=True` routes every
origin to every destination. Each pair gets its fastest itinerary
(`shortest_path=True`): the trip by the street mode alone, or the fastest
public transport trip over the departure window, whichever is faster. Pairs
without one have no rows.

The result is a `geopandas.GeoDataFrame` of `LineString`s in EPSG:4326, one
row per leg (`segment`), or a `pandas.DataFrame` with `drop_geometry=True`.
Of note:

- a street leg's line holds the whole of the first and last street
  segments, not only the parts walked or driven; the leg from the last stop
  ends at the destination itself;
- a ride follows the GTFS shape of its trip pattern, or straight lines
  between stops when the feed has no shapes;
- a walk between stops is routed again on the streets for its line and
  distance; its duration is the one public transport routing used.

## Alternatives

With `shortest_path=False`, each pair gets, besides the trip by the street
mode alone, the alternatives the multi-criteria router (McRAPTOR) finds
over the departure window, one per sequence of routes. `suboptimal_minutes`
(which must be 0 with `shortest_path=True`) keeps search branches up to
that many minutes slower than the best one, so higher values return more
itineraries. The options are numbered by `option` in this order: the trip
by the street mode alone first, then by the number of legs, then by
duration, so the first option is not the fastest when a trip with fewer
legs is slower (on Porto Alegre with `suboptimal_minutes=10`, a pair had 102
options, the first of 60.4 minutes and the fastest of 53.3):

```python
def alternatives(minutes):
    return peabiru.detailed_itineraries(
        network, points.iloc[[1]], points.iloc[[4]],
        mode=["WALK", "TRANSIT"],
        departure_datetime=dt.datetime(2019, 5, 13, 14, 0),
        shortest_path=False, suboptimal_minutes=minutes, drop_geometry=True,
    )


for minutes in [0, 1, 5]:
    print(minutes, "minutes:", alternatives(minutes)["option"].nunique(), "options")
print(alternatives(0)[["option", "departure_time", "total_duration", "segment", "mode",
                       "segment_duration", "wait", "route"]].to_string())
```

```text
0 minutes: 7 options
1 minutes: 10 options
5 minutes: 19 options
    option departure_time  total_duration  segment  mode  segment_duration  wait route
0        1       14:00:00            23.9        1  WALK              23.9   0.0      
1        2       14:04:18            10.8        1  WALK               3.6   0.0      
2        2       14:04:18            10.8        2   BUS               3.6   1.1   255
3        2       14:04:18            10.8        3  WALK               2.6   0.0      
4        3       14:05:51            11.0        1  WALK               3.6   0.0      
5        3       14:05:51            11.0        2   BUS               4.0   1.6  2441
6        3       14:05:51            11.0        3  WALK               1.9   0.0      
7        4       14:02:02            12.0        1  WALK               3.6   0.0      
8        4       14:02:02            12.0        2   BUS               4.0   1.9   346
9        4       14:02:02            12.0        3  WALK               2.6   0.0      
10       5       14:09:26            12.2        1  WALK               3.6   0.0      
11       5       14:09:26            12.2        2   BUS               4.3   2.7  2821
12       5       14:09:26            12.2        3  WALK               1.6   0.0      
13       6       14:00:43            13.1        1  WALK               3.6   0.0      
14       6       14:00:43            13.1        2   BUS               3.5   1.2   397
15       6       14:00:43            13.1        3  WALK               4.8   0.0      
16       7       14:06:46            13.5        1  WALK               3.6   0.0      
17       7       14:06:46            13.5        2   BUS               3.4   2.2   525
18       7       14:06:46            13.5        3  WALK               4.2   0.0
```

With a fare structure, the alternatives come with the fare of each trip
(`total_fare`) and the fare paid by the end of each leg
(`cumulative_fare`); see [Fares](fares.md#alternative-itineraries-and-their-fares).

## Pairs

Origins and destinations are paired row by row, and a single origin or
destination is repeated to match the other, with a warning; with
`all_to_all=True` every origin is routed to every destination. The street
examples below use the sample network of Sao Paulo, which is quicker to
build:

```python
import warnings

spo = peabiru.build_network(peabiru.sample_data_path(), n_threads=2)
spo_points = peabiru.sample_points()
pairs = peabiru.detailed_itineraries(
    spo, spo_points.iloc[:3], spo_points.iloc[3:6], mode="WALK",
    drop_geometry=True, n_threads=2,
)
every = peabiru.detailed_itineraries(
    spo, spo_points.iloc[:3], spo_points.iloc[3:6], mode="WALK",
    all_to_all=True, drop_geometry=True, n_threads=2,
)
with warnings.catch_warnings(record=True) as caught:
    warnings.simplefilter("always")
    one = peabiru.detailed_itineraries(
        spo, spo_points.iloc[:1], spo_points.iloc[3:6], mode="WALK",
        drop_geometry=True, n_threads=2,
    )
def n_pairs(trips):
    return len(trips[["from_id", "to_id"]].drop_duplicates())


print(n_pairs(pairs), "pairs;", n_pairs(every), "with all_to_all;", n_pairs(one), "from one origin")
print(caught[0].message)
```

```text
3 pairs; 9 with all_to_all; 3 from one origin
'origins' was expanded to match the number of destinations.
```

## The streets of each leg

With `osm_link_ids=True` (which needs the geometry, so not with
`drop_geometry=True`), each street leg also lists the OpenStreetMap ways
(`osm_id_list`) and the edges of the street network (`edge_id_list`, as
[`street_network_to_sf()`][peabiru.street_network_to_sf] numbers them) it
goes along, and each ride its board and alight stops (`board_stop_id`,
`alight_stop_id`, as `"<feed>:<stop_id>"`). Consecutive edges on a
roundabout give only their first ids, and connectors none:

```python
bike = peabiru.detailed_itineraries(
    spo, spo_points.iloc[[0]], spo_points.iloc[[5]], mode="BICYCLE",
    osm_link_ids=True, n_threads=2,
)
print(bike[["mode", "distance", "osm_id_list"]].to_string())
```

```text
      mode  distance                                                                                                                                                                                                     osm_id_list
0  BICYCLE      1449  [424630871, 424630809, 8579169, 779662527, 16975352, 565942870, 565942869, 211060855, 841434976, 231281385, 231281386, 153916352, 153916347, 153916351, 153878962, 436639672, 431397815, 431397814, 368723480]
```

[`street_edges()`][peabiru.street_edges] gives the names of the streets of an
`edge_id_list`, on a network built with `street_names=True`: see
[Inspecting a network](network-inspection.md#the-names-of-the-streets). For
what a driver is told along a trip by car, see
[Driving directions](driving-directions.md). On a network as large as a
country, build it with `car_hierarchy=True` for car trips that take
milliseconds: see [Large networks](driving-directions.md#large-networks). To
keep car trips off tolls, ferries or unpaved streets, see
[Tolls, ferries and unpaved streets](driving-directions.md#tolls-ferries-and-unpaved-streets).

## Car egress and turn restrictions

With `mode_egress="CAR"`, the egress is searched backwards from the
destination, and a turn restriction with two or more via ways can be read
in either order of those ways. peabiru fixes the order: every pair gets
the itineraries of a freshly built network routing that pair alone with one
thread, whatever the other pairs, the threads or the earlier calls, and a
warning, once per call, names the pairs whose itineraries the
other order of those via ways would change (on Porto Alegre, about 1 pair
in 200). Rides along GTFS shapes are cut by `shape_dist_traveled` where
the feed has it.

## Frequency-based trips

A feed may give a trip by frequency (a vehicle every 10 minutes from 6:00
to 9:00, in the GTFS table `frequencies.txt`) rather than by timetable.
Such a trip has no departure to wait for, so on a network that has any of
them public transport itineraries are routed with *expected* waits, by the
search of [`trip_options()`][peabiru.trip_options], and with no random
draws:

- A vehicle of a frequency-based trip is boarded at its expected time: a
  minute (the minimum time to board, as for any ride) plus half the headway
  after the traveller reaches the stop, or half a headway after the period
  starts if that is later, as long as that is within the period. The ride
  then takes the times of the trip.
- Where `exact_times` is 1, the departures are scheduled ones (`start_time`,
  `start_time + headway_secs`, ... before `end_time`), boarded as those of
  any scheduled trip; the trips with timetables of the same network are
  boarded as ever.
- With `shortest_path=True` the itinerary is the fastest option of
  `trip_options()` on total time over the departure minutes of
  `time_window` (within `max_fare` with a `fare_structure`). With
  `shortest_path=False` the alternatives are the trip by the street mode
  alone and the fastest trip of each departure minute (with a
  `fare_structure`, the trips of each minute that no other beats on both
  time and fare), one per sequence of routes. Trips slower than the best of
  their minute are not kept, so `suboptimal_minutes` must be 0.
- Turn restrictions are read as OpenStreetMap states them, so no pair
  depends on the searches that ran before.

Every other argument works as on a network of timetables: the modes of
access and egress, the limits, `max_rides`, fares, `osm_link_ids`,
`ride_details`, `output_dir` and the scenarios.

The result has one more column, `expected_wait`, after `wait`: `True` for a
ride boarded at an expected time, whose `wait` is the expected one and
which starts at an expected time, not at a timetabled departure. The call
warns once with [`ExpectedWaitWarning`][peabiru.ExpectedWaitWarning]. On
the sample of São Paulo that ships with the package, whose feed is
frequency-based:

```python
spo = peabiru.build_network(peabiru.sample_data_path())
spo_points = peabiru.sample_points()

with warnings.catch_warnings(record=True) as caught:
    warnings.simplefilter("always")
    trip = peabiru.detailed_itineraries(
        spo, spo_points.iloc[[0]], spo_points.iloc[[13]],
        mode=["WALK", "TRANSIT"],
        departure_datetime=dt.datetime(2019, 5, 13, 14, 0),
        drop_geometry=True,
    )
print([w.category.__name__ for w in caught])
print(trip[["departure_time", "total_duration", "segment", "mode", "segment_duration",
            "wait", "expected_wait", "route"]].to_string())
```

```text
['ExpectedWaitWarning']
  departure_time  total_duration  segment    mode  segment_duration  wait  expected_wait     route
0       14:00:00            22.0        1    WALK              14.7   0.0          False          
1       14:00:00            22.0        2  SUBWAY               1.9   2.0           True  METRÔ L1
2       14:00:00            22.0        3    WALK               3.4   0.0          False
```

The metro line runs every two minutes: the wait is the minute to board and
half the headway. The result is the same on every call and with any number
of threads. The travel time matrices of the same network draw departures
at random and report percentiles of the travel times they find, so their
times need not equal an itinerary's total. With `ride_details=True`, the
`trip_id` of such a ride is the trip of `frequencies.txt` that gives its
times. Itineraries without public transport are the same on any network
and have no such column. To silence the warning:
`warnings.simplefilter("ignore", peabiru.ExpectedWaitWarning)`.

## Trip options

To see every trip worth considering between two points, faster or cheaper, with fewer transfers or less walking, and not only the fastest one, see [`trip_options()`][peabiru.trip_options], peabiru's own multi-criteria planner: [Trip options](trip-options.md).
