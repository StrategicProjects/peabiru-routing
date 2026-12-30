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
