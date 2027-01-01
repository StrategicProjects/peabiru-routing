# Inspecting a network

These functions read a network without routing on it: where points snap to
the streets, the area the streets cover, the street and public transport
networks as GeoJSON, the names of the streets, the dates with service, and the trip patterns and
timetables as tables. Each returns a Promise.

```js
{{#include ../examples/inspect.mjs:setup}}
```

## Sizes and versions

`network.info()` gives the sizes of a network (synchronously):

```js
{{#include ../examples/network-info.mjs:info}}
```

```text
{{#include ../examples/output/network-info.txt}}
```

`vertices` and `edges` count every vertex and directed edge of the street
network, including the connectors of transit stops; `elevation` is the
slope cost function (see [Elevation](elevation.md)); `feeds` the GTFS feed
ids, in loading order; `street_names` whether the network keeps the
[names of its streets](#the-names-of-the-streets); `car_hierarchy` whether
its car trips were prepared when it was built (see
[Large networks](driving-directions.md#large-networks)); `car_only` whether it
was built [for cars alone](driving-directions.md#cars-alone); `stops`, `patterns` (trip patterns) and `services`
the sizes of the public transport network; `frequencies` whether any trip
is frequency-based. `network.buildWarnings()` lists the warnings of the
build (about the elevation raster), and
`network.workers` the number of [workers](threads.md).

## Where points snap

[`findSnap()`](api.md#findSnap) gives, for each point, the nearest point of
a street that the mode (`"WALK"` by default, `"BICYCLE"` or `"CAR"`) may
use, first within 300 metres and then within `radius` (1600 metres by
default). A point that does not snap is not routed.

```js
{{#include ../examples/inspect.mjs:snap}}
```

```text
{{#include ../examples/output/inspect.txt:1:3}}
```

The columns are `point_id`, `lat`, `lon`, `snap_lat`, `snap_lon`,
`distance` (metres, haversine on a sphere of radius 6,367,450 m) and
`found`; `snap_lat`, `snap_lon` and `distance` are `NaN` where a point does
not snap.

The 180th meridian is an edge of the map. The ways of OpenStreetMap end at
it, on both sides, and peabiru does not join them: a point meets only
streets on its own side, and no trip goes from one side to the other, on
foot, by bicycle or by car, not even on Taveuni in Fiji, which the meridian
cuts in two. A street that a file made elsewhere draws across it in one
piece is not supported: points do not meet it, and a car trip over it may
not be the fastest. The bounding box of a network with streets on both sides
(New Zealand with the Chatham Islands, Fiji, Russia) goes round the world,
and the polygons of [`isochrone()`](api.md#isochrone) are refused, with an
error, when their grid would be too large.

## The bounding box

[`streetNetworkBbox()`](api.md#streetNetworkBbox) gives the envelope of the
street network, which covers every OpenStreetMap node of the ways the
streets were made from: as a GeoJSON `Polygon` (`"polygon"`, the default),
a GeoJSON bbox `[xmin, ymin, xmax, ymax]` (`"bbox"`) or an object
(`"vector"`).

```js
{{#include ../examples/inspect.mjs:bbox}}
```

```text
{{#include ../examples/output/inspect.txt:4:11}}
```

## The street network

[`streetNetworkToSf()`](api.md#streetNetworkToSf) gives two GeoJSON
`FeatureCollection`s: `vertices`, the `Point`s at the ends of street edges
(with `index`, `park_and_ride` and `bike_sharing`, always false), and
`edges`, one `LineString` per directed street edge, the connectors of
transit stops and park-and-rides left out:

```js
{{#include ../examples/inspect.mjs:streets}}
```

```text
{{#include ../examples/output/inspect.txt:12:25}}
```

`length` is in metres and `car_speed` in km/h; `walk`, `car` and `bicycle`
say which modes may use the edge, and `bicycle_lts` is its level of traffic
stress (see [Scenarios](scenarios.md)). `osm_id` is the OpenStreetMap way
the edge comes from.

## The names of the streets

A network built with `streetNames: true` also keeps the names of its
streets, and [`streetEdges()`](api.md#streetEdges) gives them for the edges
asked for, with the number of the road (`ref`), where it leads
(`destination`), the number of the exit (`junction_ref`), whether it is a
roundabout or a ramp, and the length. The edges are numbered as `edge_index`
above, and an itinerary with `osmLinkIds: true` lists those it goes along in
`edge_id_list`, which `streetEdges()` takes as it is. By car, from one point
to another:

```js
{{#include ../examples/street-names.mjs:names}}
```

```text
{{#include ../examples/output/street-names.txt:1:8}}
```

The names are those of OpenStreetMap, and null where it has none. On a
network built without them the texts are all null, with a warning.

On a network built with `roadFeatures: true`, which knows
its [tolls, ferries and unpaved streets](driving-directions.md#tolls-ferries-and-unpaved-streets), each
edge also has its `surface` (`"paved"`, `"rough_paved"`, `"cobble"`, `"compacted"`,
`"gravel"`, `"earth"` or `"soft"`, and null where its tags do not say it) and
whether it has a `toll`, is a `ferry` or is `unpaved`. A street with no tag of its
surface can be `unpaved` too, when it is taken for it by its class and the streets
around it.

## The public transport network

[`transitNetworkToSf()`](api.md#transitNetworkToSf) gives `stops` (a
`Point` per stop, with `stop_index`, `stop_id` prefixed by the feed id,
`stop_name` and `linked_to_street`; a stop not linked to the streets has a
`null` geometry) and `routes`, one feature per trip pattern, with
`agency_id`, `agency_name`, `route_id`, `long_name`, `short_name` and
`mode`. A route's line is the GTFS shape of the trip that made the pattern
or, without one, the positions of its linked stops; patterns without a line
are left out, and a line whose points are all the same is a `Point`.

```js
{{#include ../examples/inspect.mjs:transit}}
```

```text
{{#include ../examples/output/inspect.txt:26:40}}
```

## Dates with service

[`checkTransitAvailability()`](api.md#checkTransitAvailability) counts the
services active on each date: given as `dates` (`"YYYY-MM-DD"` strings or
`Date`s, read in local time), as a range from `startDate` to `endDate`, or,
with neither, the dates on which some trip runs, found from the network.
`total_services` counts every service of the feeds, used by trips or not.
The routing functions make the same check on the departure date: none
active is an error, fewer than 20% a warning.

```js
{{#include ../examples/inspect.mjs:availability}}
```

```text
{{#include ../examples/output/inspect.txt:41:48}}
```

`await network.transitAvailability(date)` gives the same two counts for one
date.

## Trip patterns and timetables

[`transitPatterns()`](api.md#transitPatterns) gives the timetable the
network routes on as tables (arrays of rows): `patterns` (a trip pattern is
the trips of a route that call at the same stops in the same order),
`pattern_stops` (the stops of each pattern, with `shape_dist`, the metres
from its first stop along the line of its rides), `trips` and, with
`stopTimes: true`, `stop_times`, the time of every trip at every stop in
seconds. Patterns are numbered from 0, as the network holds them; the stops
of a pattern from 1.

With `rideDetails: true`, the legs of
[`detailedItineraries()`](api.md#detailedItineraries) and
[`tripOptions()`](api.md#tripOptions) name the `pattern` and the `trip_id`
of each ride and the positions of the stops where it boards and alights
(`board_stop_sequence`, `alight_stop_sequence`). Joined to the tables, a
ride gives the stops it passes and the time at each (counted from the
start of the vehicle on the frequency-based routes of the sample, from
midnight on scheduled ones):

```js
{{#include ../examples/inspect.mjs:patterns}}
```

```text
{{#include ../examples/output/inspect.txt:49:63}}
```

The table `frequencies` has the periods of the trips of `frequencies.txt`:
a vehicle leaves the first stop at `start` and every `headway` seconds
after it, before `end`.

## Supply by route and time band

[`transitSupply()`](api.md#transitSupply) reads from that timetable what
the network offers on a date: for each route and direction and each time
band, the trips, the headways, the running times, the length and speed of
the line, the vehicle-hours and the vehicle-kilometres. A trip belongs to
the band in which it leaves its first stop, and a frequency trip counts as
its departures. Without `timeBands` the whole day is one band:

```js
{{#include ../examples/inspect.mjs:supply}}
```

```text
{{#include ../examples/output/inspect.txt:64:66}}
```

`by: "route_id"` gives one row per route and band, and `by: "pattern"` one
per trip pattern. The median and the percentiles of the running times are
taken without interpolation, the mean of the two neighbours where the
quantile falls between two values. `distance` and the columns that come
from it are null where the line of a pattern cannot be measured, as in
most of this sample, whose lines leave the streets of the crop.

`cycle_time` and `vehicles` are a planning formula, not a schedule: the
cycle is the median running time of the two directions of the route in
the band plus two layovers (`layover`, 600 seconds unless told), and the
vehicles are the cycle over the mean headway, rounded up. Where a route
has trips of one direction only, the way back is taken to last as long,
and `cycle_assumed` says so.

## Vehicles of the timetable

[`transitVehicles()`](api.md#transitVehicles) counts the vehicles the
timetable itself needs, trip by trip. A block of the feed (`block_id`) is
one vehicle; the other trips of a route are chained, a vehicle that ends a
trip at a stop taking a later trip of the route that leaves from the same
stop. For that way of chaining the count is exact: no assignment of the
trips to vehicles that only leave from where they arrived uses fewer.
Vehicles are not moved empty between terminals nor lent between routes,
so a schedule with deadheading or interlining can need fewer. The count
depends much on `terminalRadius`, the distance within which two terminals
of a route are one place: with 0 (the default) it is an upper bound, which
can be far above what runs when the two directions of a route end at
different stops of a terminal, and `peak_vehicles`, the most vehicles on a
trip at one time, is the lower bound. `summary`
has one row per route and a last one for all of them; `in_service` has the
vehicles on a trip every `resolution` seconds, for a chart of the day:

```js
{{#include ../examples/inspect.mjs:vehicles}}
```

```text
{{#include ../examples/output/inspect.txt:67:}}
```

## GTFS errors

GTFS feeds are checked when a network is built, with the checks of the
validator gtfs-lib (Conveyal). [`getGtfsErrors()`](api.md#getGtfsErrors)
reads the feeds again and returns the errors, one row per error, feed by feed in the order
gtfs-lib finds them: `file` (the table, without `.txt`), `line` (the
record, the header being line 1; 0 for a whole table), `type` (gtfs-lib's
class of error), `field`, `id` (the key concerned, for duplicate keys and
suspect stop locations) and `priority` (`"HIGH"`, `"MEDIUM"`, `"LOW"` or
`"UNKNOWN"`). A `Network` does not keep its feeds, so pass them as
`buildNetwork()` takes them:

```js
{{#include ../examples/gtfs-errors.mjs:errors}}
```

```text
{{#include ../examples/output/gtfs-errors.txt:1:5}}
```

`buildNetwork()` refuses feeds with errors of priority `HIGH`: it rejects with an `Error` that names each feed and
its number of such errors, and `getGtfsErrors()` on the same feeds tells
which they are. Errors of lower priority do not stop the build.

```js
{{#include ../examples/gtfs-errors.mjs:refused}}
```

```text
{{#include ../examples/output/gtfs-errors.txt:6:}}
```

When gtfs-lib fails on a feed instead of listing errors,
`getGtfsErrors()` rejects with an
`Error` naming the cause. GTFS-Flex zones (`locations.geojson`) and
location groups are read as gtfs-lib reads them, for its errors; on-demand
trips are not routed.
