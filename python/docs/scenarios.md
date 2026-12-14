# Scenarios

The routing functions take three arguments that change the street network
for one call, without building it again:

- `new_carspeeds`: new car speeds, by OpenStreetMap way or inside polygons;
- `carspeed_scale`: a factor for the car speeds of every other street;
- `new_lts`: new levels of traffic stress (LTS) for cycling, by
  OpenStreetMap way or near lines.

They are accepted by [`travel_time_matrix()`][peabiru.travel_time_matrix],
[`accessibility()`][peabiru.accessibility],
[`expanded_travel_time_matrix()`][peabiru.expanded_travel_time_matrix],
[`arrival_travel_time_matrix()`][peabiru.arrival_travel_time_matrix] and
[`detailed_itineraries()`][peabiru.detailed_itineraries]. A scenario
changes the street search from the origins (the trip without public
transport, and access to it by bicycle or car) but not the egress from the
stops. The examples use the sample
network; the OpenStreetMap ids come from its primary roads:

```python
import geopandas as gpd
import pandas as pd

import peabiru

network = peabiru.build_network(peabiru.sample_data_path(), n_threads=2)
points = peabiru.sample_points()
edges = peabiru.street_network_to_sf(network)["edges"]
primary = edges[edges["street_class"] == "PRIMARY"]
primary_ids = primary["osm_id"].unique()


def summary(mode, **scenario):
    """Pairs reached and their mean travel time, by one street mode."""
    ttm = peabiru.travel_time_matrix(network, points, points, mode=mode,
                                     n_threads=2, **scenario)
    return len(ttm), round(float(ttm["travel_time_p50"].astype(float).mean()), 2)


print(len(primary_ids), "primary ways;", "by car:", summary("CAR"))
```

```text
88 primary ways; by car: (729, 7.66)
```

## Car speeds by way

`new_carspeeds` as a DataFrame has columns `osm_id`, `max_speed` and
`speed_type`. With `speed_type="scale"`, `max_speed` multiplies the car
speed of the way's edges; with `"km/h"` it replaces it. A value of 0
closes the way to cars. `carspeed_scale` multiplies the speeds of the
edges `new_carspeeds` leaves out (all of them without `new_carspeeds`):

```python
slower = pd.DataFrame({"osm_id": primary_ids, "max_speed": 0.5, "speed_type": "scale"})
at_20 = pd.DataFrame({"osm_id": primary_ids, "max_speed": 20.0, "speed_type": "km/h"})
closed = pd.DataFrame({"osm_id": primary_ids, "max_speed": 0.0, "speed_type": "scale"})
print("primary roads at half speed:", summary("CAR", new_carspeeds=slower))
print("primary roads at 20 km/h:   ", summary("CAR", new_carspeeds=at_20))
print("primary roads closed:       ", summary("CAR", new_carspeeds=closed))
print("every street at 80%:        ", summary("CAR", carspeed_scale=0.8))
print("20 km/h, the rest at 80%:   ", summary("CAR", new_carspeeds=at_20, carspeed_scale=0.8))
```

```text
primary roads at half speed: (729, 7.76)
primary roads at 20 km/h:    (729, 7.81)
primary roads closed:        (651, 7.74)
every street at 80%:         (729, 8.36)
20 km/h, the rest at 80%:    (729, 8.47)
```

With the primary roads closed, one of the points, which snaps to one of
them, can only reach itself by car, and so 78 pairs are lost.

## Car speeds in polygons

`new_carspeeds` as a GeoDataFrame of polygons in WGS 84 has columns
`poly_id` (strings), `scale` (a factor) and `priority` (integers). Each
street edge takes the factor of the polygon it meets with the highest
priority (ties: the one it overlaps most); `carspeed_scale` applies to the
edges outside every polygon:

```python
bbox = peabiru.street_network_bbox(network, "vector")
centre = gpd.points_from_xy([(bbox["xmin"] + bbox["xmax"]) / 2],
                            [(bbox["ymin"] + bbox["ymax"]) / 2])
zone = gpd.GeoDataFrame(
    {"poly_id": ["centre"], "scale": [0.3], "priority": [1]},
    geometry=centre.buffer(0.005),  # about 500 m around the centre
    crs="EPSG:4326",
)
print("30% of the speed within 500 m of the centre:", summary("CAR", new_carspeeds=zone))
```

```text
30% of the speed within 500 m of the centre: (729, 9.85)
```

## Levels of traffic stress

`max_lts` (2 by default) is the highest level of traffic stress, from 1 to
4, a cyclist rides on. `new_lts` changes the level of streets: as a
DataFrame with columns `osm_id` and `lts` (integers), or as a GeoDataFrame
of lines in WGS 84 with columns `line_id`, `lts` (1 to 4) and `priority`,
where each street edge takes the level of the line closest to it among
those whose bounding box meets its own:

```python
calm = pd.DataFrame({"osm_id": primary_ids, "lts": 1})
lanes = gpd.GeoDataFrame(
    {"line_id": primary["edge_index"].astype(str), "lts": 1, "priority": 1},
    geometry=primary.geometry.values,
    crs="EPSG:4326",
)
print("by bicycle:                 ", summary("BICYCLE"))
print("primary roads at LTS 1:     ", summary("BICYCLE", new_lts=calm))
print("cycle lanes along them:     ", summary("BICYCLE", new_lts=lanes))
```

```text
by bicycle:                  (729, 12.12)
primary roads at LTS 1:      (729, 11.52)
cycle lanes along them:      (729, 11.17)
```

The lines lower the stress of more streets than the way ids do: an edge
takes the level of the closest line whose bounding box meets its own, so
the streets next to a primary road, whose bounding boxes meet a line's,
get level 1 too.

## What is an error

Car speeds are kept as 16-bit integers of centimetres per second. A
scenario that does not fit them is an error rather than a result:

- a car speed that would pass that range or come
  to 0 or less (a negative factor or speed, a polygon `scale` of `math.inf`
  or 0, a `carspeed_scale` far above 1), and a `carspeed_scale` beyond the
  32-bit float range;
- a `carspeed_scale` of NaN;
- a polygon that is not valid, and a tie with no winner: two polygons of
  the same priority and different scales that overlap a way by the same
  length (give one of them a higher priority).

```python
backwards = pd.DataFrame({"osm_id": primary_ids, "max_speed": -1.0, "speed_type": "scale"})
try:
    summary("CAR", new_carspeeds=backwards)
except ValueError as e:
    print(str(e)[:72], "...")
```

```text
the scenario leaves 140 street edges open to cars with a speed of 0 or l ...
```

On a network with an elevation raster, a call with a scenario runs without
the slope costs, with a warning (see [Elevation](elevation.md#elevation-and-scenarios)).

## Public transport: a network with another timetable

The scenarios above change the streets for one call. A change to public
transport is made another way:
[`apply_transit_scenario()`][peabiru.apply_transit_scenario] takes a
network and gives a new one, with more or fewer departures on some routes
([`scale_frequency()`][peabiru.scale_frequency]), trips taken out
([`remove_trips()`][peabiru.remove_trips]) or faster or slower running
([`adjust_speed()`][peabiru.adjust_speed]). The new network is used like
any other, and the one it came from stays as it was, so before and after
are the same call on two networks. The two share the streets and the stops
in memory, and making one takes a fraction of a second.

```python
transit_scenario = peabiru.apply_transit_scenario(network, [
    # twice the departures of line 7 in the morning
    peabiru.scale_frequency("CPTM L07", 2, start="06:00", end="10:00"),
    # line 10 runs 20% faster
    peabiru.adjust_speed("CPTM L10", 1.2),
    # one direction of line 11 is taken out
    peabiru.remove_trips("CPTM L11", direction_id=1),
])
print(peabiru.transit_scenario_summary(transit_scenario).to_string())
```

```text
   modification             type  route_id  factor  patterns  stops_added  trips_before  trips_after  departures_before  departures_after
0             1  scale_frequency  CPTM L07     2.0         2            0             0            0                 76               150
1             2     adjust_speed  CPTM L10     1.2         2            0             0            0                364               364
2             3     remove_trips  CPTM L11     NaN         1            0             0            0                223                 0
```

Each modification acts on the trips of its routes, which `direction_id`,
`pattern`, `trip_id` and the time of day from `start` to `end` narrow
down; the reference of each function has its exact rule. The summary
counts what each one changed: `trips_*` are scheduled trips,
`departures_*` those of trips of `frequencies.txt`, which is how this feed
describes its service.
[`transit_supply()`][peabiru.transit_supply] of the two networks shows the
change by route:

```python
routes = ["CPTM L07", "CPTM L10", "CPTM L11"]
show = ["route_id", "direction_id", "trips", "headway_mean", "running_time_median"]
for net in (network, transit_scenario):
    supply = peabiru.transit_supply(net, "2019-05-13")
    print(supply.loc[supply["route_id"].isin(routes), show].round(1).to_string(index=False))
```

```text
route_id  direction_id  trips  headway_mean  running_time_median
CPTM L07             0    161         445.5               8160.0
CPTM L07             1    161         445.5               8160.0
CPTM L10             0    182         394.5               5040.0
CPTM L10             1    182         394.5               5040.0
CPTM L11             0    223         323.2               5040.0
CPTM L11             1    223         323.2               5040.0
route_id  direction_id  trips  headway_mean  running_time_median
CPTM L07             0    198         361.8               8160.0
CPTM L07             1    198         361.8               8160.0
CPTM L10             0    182         394.5               4200.0
CPTM L10             1    182         394.5               4200.0
CPTM L11             0    223         323.2               5040.0
```

And the routing functions give the effect on travel times. Here every
route runs 30% faster:

```python
import datetime

all_routes = peabiru.transit_patterns(network)["patterns"]["route_id"].unique()
faster = peabiru.apply_transit_scenario(network, peabiru.adjust_speed(all_routes, 1.3))


def by_transit(net):
    ttm = peabiru.travel_time_matrix(
        net, points, points, mode=["WALK", "TRANSIT"],
        departure_datetime=datetime.datetime(2019, 5, 13, 14), time_window=30,
        seed=1, n_threads=2)
    return round(float(ttm["travel_time_p50"].astype(float).mean()), 2)


print("before:", by_transit(network), "after:", by_transit(faster))
```

```text
before: 18.03 after: 17.65
```

A scenario can be applied to a scenario, and
[`save_network()`][peabiru.save_network] keeps one in a file, with its
summary. A modification that selects no trip is an error that says which
one and why, instead of a scenario that silently changes nothing:

```python
try:
    peabiru.apply_transit_scenario(
        network, peabiru.remove_trips("CPTM L07", start="03:00", end="03:30"))
except ValueError as e:
    print(e)
```

```text
modification 1 (remove_trips): no trip of the routes 'CPTM L07' selected leaves its first stop, and no frequency period runs, from 03:00:00 to 03:30:00
```

## Public transport: new stops, new routes and other ways

Three more modifications change the lines themselves.
[`add_stops()`][peabiru.add_stops] adds stops,
[`add_route()`][peabiru.add_route] a route that runs every so many minutes
along a list of stops, and [`reroute()`][peabiru.reroute] sends trips of a
route another way between two of their stops. They go in the same list as
the others, in order: a stop is added before the route that calls at it.

```python
stops = peabiru.transit_patterns(network)["pattern_stops"]
stops = list(stops.loc[stops["pattern"] == 0, "stop_id"])  # the stops of bus route 2002-10

lines = peabiru.apply_transit_scenario(network, [
    # a stop on a street the route does not pass
    peabiru.add_stops([{"stop_id": "new:1", "lat": -23.54365, "lon": -46.63264,
                        "stop_name": "New stop"}]),
    # a route from the terminal to the end of 2002-10 by the new stop:
    # every 10 minutes in the morning, every 20 until 20:00, at 20 km/h
    peabiru.add_route(
        "N1", [stops[0], "new:1", stops[21]],
        headways=[{"start": "06:00", "end": "09:00", "headway": 600},
                  {"start": "09:00", "end": "20:00", "headway": 1200}],
        speed=20, route_short_name="N1"),
    # from 12:00 to 18:00 route 2002-10 goes from its third stop to its
    # sixth by the new stop, in 90 and 120 seconds, standing 15 s there
    peabiru.reroute("2002-10", stops[2], stops[5], via=["new:1"], times=[90, 120],
                    dwell=15, start="12:00", end="18:00"),
])
summary = peabiru.transit_scenario_summary(lines)
print(summary.drop(columns=["factor", "trips_before", "trips_after"]).to_string())
```

```text
   modification       type route_id  patterns  stops_added  departures_before  departures_after
0             1  add_stops                  0            1                  0                 0
1             2  add_route       N1         1            0                  0                51
2             3    reroute  2002-10         1            0                 58                58
```

New stops are linked to the streets as the stops of a feed are when the
network is built, and the transfers around them are found the same way,
so the network of the scenario has its own copy of the streets: it takes
longer to make than the scenarios of the section before, and holds more
memory. The new route and the new way come after the patterns the network
had, which keep their numbers:

```python
tables = peabiru.transit_patterns(lines, stop_times=True)
print(tables["patterns"].tail(2).to_string())
# the new route: its stops, the distance along the streets, the times
new_route = tables["pattern_stops"].merge(tables["stop_times"])
print(new_route[new_route["trip_id"] == "N1:1"].round(1).to_string(index=False))
```

```text
    pattern route_id  direction_id mode  n_stops  n_trips   shape_id
36       36       N1          <NA>  BUS        3        1  N1:shape1
37       37  2002-10             0  BUS       21        1       None
 pattern  stop_sequence            stop_id  pickup  dropoff  shape_dist trip_id  arrival  departure
      36              1 spo_gtfs:800016549    True     True         0.0    N1:1        0          0
      36              2              new:1    True     True      1112.3    N1:1      200        200
      36              3 spo_gtfs:800015053    True     True      1609.9    N1:1      290        290
```

With `speed`, the time of each stretch is that of the shortest way between
the two stops along the streets cars may use; `times` gives the seconds of
each stretch instead. A new route runs every day unless `service_id` names
a service of the network. The trips `reroute()` selects move to a new
pattern, and the others stay on the old way: here the trip of
`frequencies.txt` is split in two, `2002-10-0` with the periods outside
12:00 to 18:00 and `2002-10-0:r1` with those inside. The reference of each
function has the exact rules.

A point by the new stop is now four minutes nearer to the terminal:

```python
import pandas as pd

od = pd.DataFrame({"id": ["terminal", "new stop"], "lat": [-23.5472, -23.5437],
                   "lon": [-46.6296, -46.6326]})
for name, net in (("before", network), ("after", lines)):
    ttm = peabiru.travel_time_matrix(
        net, od.iloc[:1], od.iloc[1:], mode=["WALK", "TRANSIT"],
        departure_datetime=datetime.datetime(2019, 5, 13, 14), time_window=30,
        seed=1, max_walk_time=10)
    print(name, int(ttm["travel_time_p50"].iloc[0]), "min")
```

```text
before 14 min
after 10 min
```
