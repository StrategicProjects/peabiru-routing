# Scenarios

Three options change the street network for one call, without building it
again: car speeds by way or by area (`newCarspeeds`), a factor for every
other car speed (`carspeedScale`), and the cyclists' levels of traffic
stress (`newLts`). They are taken by `travelTimeMatrix()`,
`accessibility()`, `expandedTravelTimeMatrix()`,
`arrivalTravelTimeMatrix()` and `detailedItineraries()`.

The examples compare the mean travel time between the 27 points of the São
Paulo sample under each scenario:

```js
const network = await peabiru.buildNetwork({ pbf: await readFile("spo_osm.pbf") });
```

## Car speeds

`carspeedScale` multiplies the car speed of every edge that `newCarspeeds`
leaves out (all of them when there is no `newCarspeeds`); it is 1 by
default:

```js
{{#include ../examples/scenarios.mjs:scale}}
```

```text
{{#include ../examples/output/scenarios.txt:1:2}}
```

`newCarspeeds` as a table (an object of columns, or an array of row
objects) changes the speed of the edges of the OpenStreetMap ways it
lists, with columns `osm_id`, `max_speed` and `speed_type`, the same for
every row: `"km/h"` (the speed itself; 0 closes the way to cars) or
`"scale"` (a factor for the way's car speed). The way ids can come from
the network itself, with [`streetNetworkToSf()`](network.md):

```js
{{#include ../examples/scenarios.mjs:ways}}
```

```text
{{#include ../examples/output/scenarios.txt:3:5}}
```

Closing ways leaves some pairs unreachable, which leave the matrix (here 651
of 729 pairs remain).

`newCarspeeds` can also be a GeoJSON `FeatureCollection` of `Polygon`s or
`MultiPolygon`s (WGS 84) with properties `poly_id` (a string), `scale` (a
number) and `priority` (an integer): each street edge takes the `scale` of
the polygon it meets with the highest priority (on a tie, the one it
overlaps most):

```js
{{#include ../examples/scenarios.mjs:polygon}}
```

```text
{{#include ../examples/output/scenarios.txt:6}}
```

Car speeds are kept as 16-bit integers of centimetres per second, so a
factor or speed that would come out as 0 or less there (a negative factor
or speed, a polygon `scale` of `Infinity` or 0, a `carspeedScale` far above
1) is an error, as are polygons that are not valid and a tie with no
winner: two polygons of the same priority and different scales that
overlap a way by the same length (give one of them a higher priority).

## Levels of traffic stress

Cyclists ride on streets up to `maxLts` (2 by default) of the four levels
of traffic stress every street gets. `newLts` changes those levels: as
a table with columns `osm_id` and `lts` (an integer from 1 to 4), for the
edges of the ways it lists; or as a GeoJSON `FeatureCollection` of
`LineString`s with properties `line_id`, `lts` (1 to 4) and `priority`,
where each street edge takes the level of the line closest to it among
those whose bounding box meets its own (`priority` is not used).

```js
{{#include ../examples/scenarios.mjs:lts}}
```

```text
{{#include ../examples/output/scenarios.txt:7:}}
```

## What a scenario changes

A scenario changes the street search from the origins: the trip without
public transport, and the way to the stops by bicycle or car. It does not
change the trip from the last stop to the destination. On a network built
with an [elevation raster](elevation.md), a call with a scenario routes
without the slope costs, with a warning that says so.

## Public transport: a network with another timetable

The options above change the streets for one call. A change to public
transport is made another way:
[`applyTransitScenario()`](api.md#applyTransitScenario) takes a network
and resolves to a new one, with more or fewer departures on some routes
(`scale_frequency`), trips taken out (`remove_trips`) or faster or slower
running (`adjust_speed`). The modifications are plain objects, applied in
order. The new network is used like any other, and the one it came from
stays as it was, so before and after are the same call on two networks:

```js
const network = await peabiru.buildNetwork({
  pbf: await readFile("spo_osm.pbf"),
  gtfs: [{ name: "spo_gtfs.zip", data: await readFile("spo_gtfs.zip") }],
});
{{#include ../examples/transit-scenario.mjs:apply}}
```

```text
{{#include ../examples/output/transit-scenario.txt:1:3}}
```

Each modification acts on the trips of the routes in `routeId`, which
`directionId`, `pattern`, `tripId` and the time of day from `start` to
`end` narrow down; [`TransitModification`](api.md#TransitModification)
has the exact rule of each type. The keys of the scenario file of the
command line (`route_id`, `direction_id`, `trip_id`, `from_stop_id`,
`to_stop_id`) are accepted too, so `JSON.parse` of such a file is a list of
modifications as it is.
[`transitScenarioSummary()`](api.md#transitScenarioSummary) counts what
each one changed: `trips_*` are scheduled trips, `departures_*` those of
trips of `frequencies.txt`, which is how this feed describes its service.
`transitSupply()` of the two networks shows the change by route:

```js
{{#include ../examples/transit-scenario.mjs:supply}}
```

```text
{{#include ../examples/output/transit-scenario.txt:4:14}}
```

And the routing functions give the effect on travel times:

```js
{{#include ../examples/transit-scenario.mjs:matrix}}
```

```text
{{#include ../examples/output/transit-scenario.txt:15:16}}
```

A modification that selects no trip is an error that says which one and
why, instead of a scenario that silently changes nothing:

```js
{{#include ../examples/transit-scenario.mjs:error}}
```

```text
{{#include ../examples/output/transit-scenario.txt:17}}
```

A scenario can be applied to a scenario, and `toBytes()` keeps one, with
its summary. On a network that routes on the calling thread the two
networks share the streets and the stops in memory, and the scenario is
made in a fraction of a second. On a network with
[workers](threads.md) the scenario has as many workers of its own, each
with its copy of the network, as `loadNetwork()` would give. Either way
each network is freed on its own:

```js
{{#include ../examples/transit-scenario.mjs:free}}
```

## Public transport: new stops, new routes and other ways

Three more types of modification change the lines themselves. `add_stops`
adds stops, `add_route` a route that runs every so many minutes along a
list of stops, and `reroute` sends trips of a route another way between
two of their stops. They go in the same list as the others, in order: a
stop is added before the route that calls at it.

```js
{{#include ../examples/transit-lines.mjs:apply}}
```

```text
{{#include ../examples/output/transit-lines.txt:1:3}}
```

New stops are linked to the streets as the stops of a feed are when the
network is built, and the transfers around them are found the same way,
so the network of the scenario has its own copy of the streets: it takes
longer to make than the scenarios of the section before, and holds more
memory. The new route and the new way come after the patterns the network
had, which keep their numbers:

```js
{{#include ../examples/transit-lines.mjs:patterns}}
```

```text
{{#include ../examples/output/transit-lines.txt:4:8}}
```

With `speed`, the time of each stretch is that of the shortest way between
the two stops along the streets cars may use; `times` gives the seconds of
each stretch instead. A new route runs every day unless `serviceId` names
a service of the network. The trips `reroute` selects move to a new
pattern, and the others stay on the old way: here the trip of
`frequencies.txt` is split in two, `2002-10-0` with the periods outside
12:00 to 18:00 and `2002-10-0:r1` with those inside.
[`TransitModification`](api.md#TransitModification) has the exact rules.

A point by the new stop is now four minutes nearer to the terminal:

```js
{{#include ../examples/transit-lines.mjs:matrix}}
```

```text
{{#include ../examples/output/transit-lines.txt:9:10}}
```
