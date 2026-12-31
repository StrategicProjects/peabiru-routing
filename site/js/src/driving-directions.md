# Driving directions

[`drivingDirections()`](api.md#drivingDirections) gives what a driver is
told along the fastest car trip of each pair of points: one row per
maneuver, with the street that follows, the metres and seconds to the next
one, and the line between the two. The names come from OpenStreetMap, so the
network has to be built with `streetNames: true`; any other is an error.

```js
{{#include ../examples/directions.mjs:steps}}
```

```text
{{#include ../examples/output/directions.txt:1:12}}
```

As in [Detailed itineraries](itineraries.md), points are paired row by row
unless `allToAll: true`, and the result is a GeoJSON `FeatureCollection` with
one line per maneuver or, with `dropGeometry: true`, an array of rows. Pairs
without a car trip have none. A row:

```js
{{#include ../examples/directions.mjs:row}}
```

```text
{{#include ../examples/output/directions.txt:13:31}}
```

`type` and `modifier` are words of a fixed list, those of the route steps of
[OSRM](https://project-osrm.org), to write the instructions from in any
language; the columns are described in
[`ManeuverRow`](api.md#ManeuverRow), and what gets a maneuver and what does
not in [`drivingDirections()`](api.md#drivingDirections).

The way is that of `detailedItineraries()` with `mode: "CAR"`, and the
durations of a pair add up to the duration of that itinerary. The distances
and the lines are of what is driven, from where the origin meets the street
to where the destination does. For the directions along a GPS trace or a
line, see [Map matching](map-matching.md).

## Large networks

The search for a car trip goes over much of the network when the trip is long.
A network built with `carHierarchy: true` has its car trips prepared, and finds
them by looking at some hundreds of places:

```js
{{#include ../examples/directions.mjs:hierarchy}}
```

```text
{{#include ../examples/output/directions.txt:40}}
```

The travel times are the same, to the second. Where several ways take the same
time another of them may be given, so that streets and metres can differ. The
price is paid when the network is built, and in its memory. Measured on the
streets of Helsinki (634,008 vertices, with street names), in Node 24 on an
Apple M2 Pro, with 400 trips between random points:

| | Without | With `carHierarchy` |
|---|---|---|
| Build | 5.1 s | 8.4 s |
| Memory of the network, read with `loadNetwork()` | 136 MB | 218 MB |
| Bytes of `toBytes()` | 56 MB | 98 MB |
| First trip | 0.5 s | 2 ms |
| Mean of the next | 13 ms | 0.4 ms |

With workers, each builds the hierarchy and holds its own copy of it, as of the
rest of the network. A larger region is better built and saved in R, in Python
or with the command line, which use every core, and read here with
`loadNetwork()`: the streets of Chile with their hierarchy (513 MB saved) are
read in about a second and take 1.1 GB.

`detailedItineraries()` and `tripOptions()` use it too, for their direct car
trips. `matchTrace()` does not, nor do travel time matrices, `accessibility()`,
`isochrone()` and car trips to and from public transport. A call that changes
the speeds of cars (`newCarspeeds`, `carspeedScale`) searches without it.

## The format of OSRM

With `format: "osrm"` each pair gets a route answer in the format of OSRM's
route service, whose steps are the maneuvers, for the programs that read
those. It comes parsed, as an object; the R and Python packages give the
same as JSON text.

```js
{{#include ../examples/directions.mjs:osrm}}
```

```text
{{#include ../examples/output/directions.txt:32:39}}
```

`geometry` is how the lines are written (`"polyline6"`, `"polyline"` or
`"geojson"`) and `drivingSide` the side of the road the steps report. A pair
without a trip has the code `"NoRoute"`. The steps are not always those OSRM
would give for the same way: the differences are listed in
[`drivingDirections()`](api.md#drivingDirections).
