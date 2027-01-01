# Inspecting a network

Seven functions look into a network instead of routing on it: where points
snap to the streets, the extent of the street network, the streets
themselves and their names, the public transport stops and routes, its trip
patterns and timetables, and the dates when public transport runs. The functions that return geometries need geopandas
(`pip install "peabiru[geo]"`). The examples use the sample network:

```python
import pandas as pd

import peabiru

network = peabiru.build_network(peabiru.sample_data_path(), n_threads=2)
points = peabiru.sample_points()
```

## Where points snap

Routing places each origin and destination on the nearest street the mode
may use, looked for first within 300 metres of the point and then, if there
is none, within `radius` (1,600 m by default). A point that does not snap
is not routed. [`find_snap()`][peabiru.find_snap] shows where each point
snaps, and how far away:

```python
snaps = peabiru.find_snap(network, points, mode="CAR")
print(snaps.head(3).to_string())
```

```text
          point_id        lat        lon   snap_lat   snap_lon   distance  found
0  89a8100c00fffff -23.556312 -46.628965 -23.555916 -46.629602  78.357652   True
1  89a8100c007ffff -23.557703 -46.632067 -23.558186 -46.632041  53.681610   True
2  89a8100c077ffff -23.553245 -46.628874 -23.553252 -46.628872   0.768439   True
```

The street a point snaps to depends on the mode, since some streets cannot
be used by some modes (a pedestrian street cannot be used to snap car
trips). A point too far from every street has `found` False and NaN
coordinates:

```python
far = pd.DataFrame({"id": ["far away"], "lon": [-46.70], "lat": [-23.60]})
print(peabiru.find_snap(network, far).to_string())
```

```text
   point_id   lat   lon  snap_lat  snap_lon  distance  found
0  far away -23.6 -46.7       NaN       NaN       NaN  False
```

The 180th meridian is an edge of the map. The ways of OpenStreetMap end at
it, on both sides, and peabiru does not join them: a point meets only
streets on its own side, and no trip goes from one side to the other, on
foot, by bicycle or by car, not even on Taveuni in Fiji, which the meridian
cuts in two. A street that a file made elsewhere draws across it in one
piece is not supported: points do not meet it, and a car trip over it may
not be the fastest. The bounding box of a network with streets on both sides
(New Zealand with the Chatham Islands, Fiji, Russia) goes round the world,
and the polygons of [`isochrone()`][peabiru.isochrone] are refused, with an
error, when their grid would be too large.

## The extent of the street network

[`street_network_bbox()`][peabiru.street_network_bbox] gives the box that
covers every OpenStreetMap node of the ways streets were made from, as a
polygon (a `GeoSeries`, the default), a tuple or a dict:

```python
print(peabiru.street_network_bbox(network, output="bbox"))
print(peabiru.street_network_bbox(network, output="polygon").to_wkt()[0])
```

```text
(-46.6477135, -23.5653412, -46.6113004, -23.5371085)
POLYGON ((-46.6113 -23.565341, -46.6113 -23.537108, -46.647714 -23.537108, -46.647714 -23.565341, -46.6113 -23.565341))
```

## Streets

[`street_network_to_sf()`][peabiru.street_network_to_sf] returns the
vertices and the directed edges of the street network as GeoDataFrames in
EPSG:4326. Each edge says which modes may use it, its car speed and its
level of traffic stress for cycling:

```python
streets = peabiru.street_network_to_sf(network)
edges = streets["edges"]
print(len(streets["vertices"]), "vertices,", len(edges), "edges")
print(edges.drop(columns="geometry").head(3).to_string())
```

```text
1937 vertices, 5222 edges
   edge_index   osm_id  from_vertex  to_vertex street_class   length   walk    car  car_speed  bicycle  bicycle_lts
0           0  4331470            0          1        OTHER  178.805  False   True  50.004002     True            4
1           1  4331470            1          0        OTHER  178.805  False  False  50.004002    False            4
2           2  8103459            2          3        OTHER   73.563   True   True  20.016001     True            2
```

The connectors of transit stops and park-and-rides are left out, and only
the vertices at the ends of street edges are listed, so there are fewer of
both than [`Network.info()`][peabiru.Network.info] counts. The `osm_id` and
`edge_index` of an edge are what [scenarios](scenarios.md) and
`detailed_itineraries(osm_link_ids=True)` refer to:

```python
print(edges.groupby("street_class")[["walk", "car", "bicycle"]].mean().round(2))
```

```text
              walk   car  bicycle
street_class                     
OTHER         0.97  0.25     0.65
PRIMARY       1.00  0.37     0.53
SECONDARY     1.00  0.51     0.63
TERTIARY      0.99  0.50     0.59
```

## The names of the streets

A network built with `street_names=True` also keeps the names of its
streets, and [`street_edges()`][peabiru.street_edges] gives them for the
edges asked for, with the number of the road (`ref`), where it leads
(`destination`), the number of the exit (`junction_ref`), whether it is a
roundabout or a ramp, and the length. The edges are numbered as
`edge_index` above, and an itinerary with `osm_link_ids=True` lists those it
goes along in `edge_id_list`, which `street_edges()` takes as it is. By car,
from one point to another:

```python
named = peabiru.build_network(
    peabiru.sample_data_path(), n_threads=2, street_names=True
)
trip = peabiru.detailed_itineraries(
    named, points.iloc[[0]], points.iloc[[20]], mode="CAR",
    osm_link_ids=True, n_threads=2,
)
along = peabiru.street_edges(named, trip["edge_id_list"].iloc[0])
print(along.loc[8:15, ["name", "destination", "highway", "ramp", "length_m"]].to_string())
```

```text
                          name                         destination     highway   ramp  length_m
8                 Rua Glicério                                None    tertiary  False    20.610
9                 Rua Glicério                                None    tertiary  False   109.887
10                        None  Zona Sul;Av. 23 de Maio;Zona Oeste  trunk_link   True    61.024
11                        None          Avenida Radial Leste-Oeste  trunk_link   True   257.295
12                        None          Avenida Radial Leste-Oeste  trunk_link   True   102.062
13                        None          Avenida Radial Leste-Oeste  trunk_link   True    63.144
14  Avenida Radial Leste-Oeste                                None       trunk  False   214.069
15  Avenida Radial Leste-Oeste                                None       trunk  False   134.871
```

The names are those of OpenStreetMap, and None where it has none. On a
network built without them the texts are all None, with a warning.

On a network built with `road_features=True`, which knows
its [tolls, ferries and unpaved streets](driving-directions.md#tolls-ferries-and-unpaved-streets), each
edge also has its `surface` (`"paved"`, `"rough_paved"`, `"cobble"`, `"compacted"`,
`"gravel"`, `"earth"` or `"soft"`, and None where its tags do not say it) and
whether it has a `toll`, is a `ferry` or is `unpaved`. A street with no tag of its
surface can be `unpaved` too, when it is taken for it by its class and the streets
around it.

## Public transport stops and routes

[`transit_network_to_sf()`][peabiru.transit_network_to_sf] returns the
stops and the routes of the GTFS feeds. There is one route row per trip
pattern (the trips of a route with the same stops), so a route can appear
more than once; its line is the GTFS shape of the pattern's first trip or,
without one, the positions of its stops:

```python
transit = peabiru.transit_network_to_sf(network)
stops, routes = transit["stops"], transit["routes"]
print(stops.drop(columns="geometry").head(3).to_string())
print(stops["linked_to_street"].value_counts().to_dict())
print(routes.drop(columns="geometry").head(3).to_string())
```

```text
   stop_index             stop_id              stop_name  linked_to_street
0           0  spo_gtfs:100014307    R. Silva Teles, 281              True
1           1  spo_gtfs:100014308     R. Silva Teles, 99              True
2           2  spo_gtfs:100014309  R. João Teodoro, 1331              True
{False: 506, True: 148}
  agency_id agency_name route_id                                long_name short_name mode
0         1     SPTRANS  2002-10   Term. Pq. D. Pedro Ii - Term. Bandeira    2002-10  BUS
1         1     SPTRANS  2105-10  Jd. Filhos Da Terra - Lgo. Da Concórdia    2105-10  BUS
2         1     SPTRANS  2105-10  Jd. Filhos Da Terra - Lgo. Da Concórdia    2105-10  BUS
```

Most stops of the sample feed are outside the area of the `.pbf`: they are
not linked to the street network, and their points are empty. A pattern
with no linked stop has no line and is left out; one with a single linked
stop and no shape is a `Point` (shapely has no line of one point):

```python
print(routes.geometry.geom_type.value_counts().to_dict())
```

```text
{'LineString': 22, 'Point': 6}
```

## Trip patterns and timetables

[`transit_patterns()`][peabiru.transit_patterns] gives the timetable the
network routes on as tables: the trip patterns (the trips of a route that
call at the same stops in the same order), the stops of each pattern, the
trips and, with `stop_times=True`, the time of every trip at every stop.
Patterns are numbered from 0, as the network holds them; the stops of a
pattern from 1:

```python
import datetime as dt

tables = peabiru.transit_patterns(network, stop_times=True)
print({name: len(table) for name, table in tables.items()})
print(tables["patterns"].head(3).to_string())
print(tables["pattern_stops"].head(3).to_string())
```

```text
{'patterns': 36, 'pattern_stops': 860, 'trips': 36, 'frequencies': 704, 'stop_times': 860}
   pattern route_id  direction_id mode  n_stops  n_trips shape_id
0        0  2002-10             0  BUS       22        1     None
1        1  2105-10             0  BUS       60        1     None
2        2  2105-10             1  BUS       52        1     None
   pattern  stop_sequence             stop_id  pickup  dropoff  shape_dist
0        0              1  spo_gtfs:800016549    True     True    0.000000
1        0              2  spo_gtfs:800016589    True     True  355.556802
2        0              3  spo_gtfs:800016590    True     True  659.862464
```

The table `frequencies` has the periods of the trips of
`frequencies.txt`: a vehicle leaves the first stop at `start` and every
`headway` seconds after it, before `end`.

The rides of an itinerary name their pattern, their trip and the positions
of the stops where they board and alight when asked with
`ride_details=True`, in
[`detailed_itineraries()`][peabiru.detailed_itineraries] and
[`trip_options()`][peabiru.trip_options]. Joined to these tables, a ride
gives the stops it passes and the time at each (seconds counted from the
start of the vehicle on the frequency-based routes of the sample, from
midnight on scheduled ones):

```python
trips = peabiru.trip_options(
    network, points.iloc[[10]], points.iloc[[12]],
    departure_datetime=dt.datetime(2019, 5, 13, 14, 0),
    drop_geometry=True, ride_details=True, n_threads=2,
)
legs = trips.itineraries
rides = legs[legs["pattern"].notna()].head(1)
print(rides[["mode", "route", "trip_id", "pattern", "board_stop_sequence", "alight_stop_sequence"]].to_string())
stops = rides.merge(tables["pattern_stops"], on="pattern")
stops = stops[stops["stop_sequence"].between(stops["board_stop_sequence"], stops["alight_stop_sequence"])]
stops = stops.merge(tables["stop_times"], on=["pattern", "trip_id", "stop_sequence"])
print(stops[["stop_sequence", "stop_id", "arrival", "departure", "shape_dist"]].to_string())
```

```text
  mode    route    trip_id  pattern  board_stop_sequence  alight_stop_sequence
1  BUS  2002-10  2002-10-0        0                   18                    21
   stop_sequence             stop_id  arrival  departure   shape_dist
0             18    spo_gtfs:6714596     2210       2210  3951.091579
1             19    spo_gtfs:8010197     2340       2340  4600.827333
2             20    spo_gtfs:8010157     2470       2470  4619.459354
3             21  spo_gtfs:800016949     2600       2600  4964.353634
```

## Supply by route and time band

[`transit_supply()`][peabiru.transit_supply] reads from that timetable
what the network offers on a date: for each route and direction and each
time band, the trips, the headways, the running times, the length and
speed of the line, the vehicle-hours and the vehicle-kilometres. A trip
belongs to the band in which it leaves its first stop, and a frequency
trip counts as its departures. Without `time_bands` the whole day is one
band:

```python
bands = [("05:00", "09:00"), ("09:00", "16:00"), ("16:00", "20:00")]
supply = peabiru.transit_supply(network, "2019-05-13", time_bands=bands)
columns = ["route_id", "direction_id", "band", "trips", "headway_mean",
           "running_time_median", "vehicle_hours", "cycle_time", "vehicles"]
print(supply[columns].head(3).to_string())
```

```text
  route_id  direction_id  band  trips  headway_mean  running_time_median  vehicle_hours  cycle_time  vehicles
0  2002-10             0     1     42    342.439024               2880.0           33.6      6960.0        21
1  2002-10             0     2     63    400.645161               2880.0           50.4      6960.0        18
2  2002-10             0     3     38    382.702703               2880.0           30.4      6960.0        19
```

`by="route_id"` gives one row per route and band, and `by="pattern"` one
per trip pattern. The median and the percentiles of the running times are
those of `numpy.quantile(..., method="averaged_inverted_cdf")`: no
interpolation, the mean of the two neighbours where the quantile falls
between two values. `distance` and the columns that come from it are
missing where the line of a pattern cannot be measured, as in most of
this sample, whose lines leave the streets of the crop.

`cycle_time` and `vehicles` are a planning formula, not a schedule: the
cycle is the median running time of the two directions of the route in
the band plus two layovers (`layover`, 600 seconds unless told), and the
vehicles are the cycle over the mean headway, rounded up. Where a route
has trips of one direction only, the way back is taken to last as long,
and `cycle_assumed` says so.

A feed may leave `direction_id` out. The trips of such a route cannot be
told apart by direction, so the route has one row per band, with
`direction_id` missing, that holds both directions: its headways are about
half those of each direction and its `vehicles` about twice. The call
warns once ([`SupplyDirectionWarning`][peabiru.SupplyDirectionWarning])
with the number of routes of the result that are so. For them,
`by="pattern"` gives rows of one direction, and `transit_vehicles()` the
vehicles.

## Vehicles of the timetable

[`transit_vehicles()`][peabiru.transit_vehicles] counts the vehicles the
timetable itself needs, trip by trip. A block of the feed (`block_id`) is
one vehicle; the other trips of a route are chained, a vehicle that ends
a trip at a stop taking a later trip of the route that leaves from the
same stop. For that way of chaining the count is exact: no assignment of
the trips to vehicles that only leave from where they arrived uses fewer.
Vehicles are not moved empty between terminals nor lent between routes,
so a schedule with deadheading or interlining can need fewer:

```python
fleet = peabiru.transit_vehicles(network, "2019-05-13")
print(list(fleet))
print(fleet["summary"].tail(3).to_string())
print(fleet["blocks"][["vehicle", "route_id", "trip_id", "departure", "arrival", "order"]].head(3).to_string())
```

```text
['blocks', 'in_service', 'summary']
    route_id  trips  vehicles  peak_vehicles  peak_time  vehicle_hours  layover_hours
17  METRÔ L4    748        22             22      69600     261.800000      36.866667
18  METRÔ L5    350        16             16      27300     280.000000      79.100000
19      None   7948       884            535      28200    7580.544444    2173.532222
   vehicle route_id    trip_id  departure  arrival  order
0        1  2002-10  2002-10-0          0     2880      1
1        2  2002-10  2002-10-0      14400    17280      1
2        3  2002-10  2002-10-0      15300    18180      1
```

`summary` has one row per route and a last one for all of them;
`in_service` has the vehicles on a trip every `resolution` seconds, for a
chart of the day. Terminals of a route that are a few metres apart (the
two sides of a street) are one place with `terminal_radius`, and
`layover` is the time a vehicle needs between two trips.

The count depends much on that distance: with 0 (the default) a vehicle only
leaves from the very stop it arrived at, which is an upper bound and can be
far above what runs when the two directions of a route end at different
stops of a terminal; `peak_vehicles`, the most vehicles on a trip at one
time, is the lower bound. Try a few values around the distance between the
terminals of the network.

For instance:

```python
near = peabiru.transit_vehicles(network, "2019-05-13", layover=120, terminal_radius=300)
print(near["summary"].tail(1).to_string())
```

```text
   route_id  trips  vehicles  peak_vehicles  peak_time  vehicle_hours  layover_hours
19     None   7948       637            535      28200    7580.544444    2647.931111
```

## When public transport runs

Public transport routing finds trips only on dates when services run.
[`check_transit_availability()`][peabiru.check_transit_availability]
counts the services active on given dates, and their share of all
services:

```python
print(peabiru.check_transit_availability(network, start_date="2019-05-11",
                                         end_date="2019-05-14").to_string())
```

```text
        date  total_services  active_services  pct_active
0 2019-05-11               6                4    0.666667
1 2019-05-12               6                3    0.500000
2 2019-05-13               6                3    0.500000
3 2019-05-14               6                3    0.500000
```

Give `dates` (a date, a `"YYYY-MM-DD"` string or a list of them) or both
`start_date` and `end_date`. With no date at all, it lists every date on
which a service used by some trip runs:

```python
dates = peabiru.check_transit_availability(network)
print(len(dates), "dates, from", dates["date"].min().date(), "to", dates["date"].max().date())
```

```text
4505 dates, from 2008-01-01 to 2020-05-01
```

The routing functions warn when few services run on the departure date.
To see the errors of the GTFS feeds themselves, see
[GTFS errors](gtfs-errors.md).
