# Map matching

[`matchTrace()`](api.md#matchTrace) finds the streets that a line, or the
points of a GPS trace, follow by car. Here are the points of a drive, a few
metres off the streets:

```js
{{#include ../examples/matching.mjs:route}}
```

```text
{{#include ../examples/output/matching.txt:1:9}}
```

Without `dropGeometry` the result is a GeoJSON `FeatureCollection`, with the
line driven. `edge_ids` has every street edge driven, in order, as
[`streetEdges()`](api.md#streetEdges) takes them:

```js
{{#include ../examples/matching.mjs:streets}}
```

```text
{{#include ../examples/output/matching.txt:10:23}}
```

With `output: "points"` there is one row per point: its street edge, the
metres along it (`offset`) and to it (`distance`), and its place there.

```js
{{#include ../examples/matching.mjs:points}}
```

```text
{{#include ../examples/output/matching.txt:24:37}}
```

With `output: "directions"` there is one row per maneuver, with the
properties of [`drivingDirections()`](driving-directions.md). The names come
from OpenStreetMap, so this one needs a network built with
`streetNames: true`.

```js
{{#include ../examples/matching.mjs:directions}}
```

```text
{{#include ../examples/output/matching.txt:38:50}}
```

## Traces

A trace is any of:

- points: an array of `{lon, lat}` objects, or an object of columns, in the
  order they were passed by, with `trace_id` when there is more than one
  trace;
- a GeoJSON object with lines;
- a `.gpx`, `.kml` or `.geojson` file, `{ name, data }`, with its bytes or its
  text: in a browser, those of the file that the user picks.

[`readTrace()`](api.md#readTrace) gives the points of a file, to look at or to
change first:

```js
{{#include ../examples/matching.mjs:read}}
```

```text
{{#include ../examples/output/matching.txt:51:52}}
```

The id of a trace is the name of its track, placemark or feature, when no
other has it, and else its number.

## `radius` and `gpsAccuracy`

`gpsAccuracy` says how far the points are from where the car was: their
standard deviation, in metres. The default, 10, is for the points of a phone.
For a line drawn along the streets, 5 or less also gives back loops and side
streets of a few tens of metres, which 10 may take for errors of the points.
The line of an itinerary, for instance, gives its edges back:

```js
{{#include ../examples/matching.mjs:line}}
```

```text
{{#include ../examples/output/matching.txt:53:53}}
```

`radius` is how far from a point its street may be, at most. Keep it at four
times `gpsAccuracy` or more: with less, points that are on a street are left
out and the trace breaks into pieces. For noisy points raise both, as in
`{ gpsAccuracy: 20, radius: 100 }`; a larger radius takes longer.

## Gaps

Where the points follow no street, the trace has a gap: a row with `matched`
false, the line it came with, no edges and no duration. This one leaves the
network after its fifth point and comes back:

```js
{{#include ../examples/matching.mjs:gaps}}
```

```text
{{#include ../examples/output/matching.txt:54:56}}
```

There is a gap at the points with no street near enough, between two points
with no way from one to the other, or only one much longer than the straight
line (more than 100 m plus five times the larger of it and the usual distance
from one point to the next) or than 200 km, and where the points cross a street
without following it. A trace that follows no street at all is one gap, with a
warning.

A stretch starts at the place of its first point and ends at that of its last:
points that noise puts before the one or after the other are held there, so
that they add nothing to the distance. Points closer to each other than twice
`gpsAccuracy` say nothing of where the car goes and are placed on the way found
by the others, even where that is farther than `radius` from them.

## What is not done

- The times of the points are not read: durations are those of the network,
  as in a car itinerary along the same way.
- Only the car is supported: any other `mode` is an error.
- A KMZ file has to be unzipped first.
- A car that turns round and goes back by less than five times `gpsAccuracy`
  is taken for an error of the points.
- Between points far apart the fastest way is all there is to go by.

## The format of OSRM

With `output: "directions"` and `format: "osrm"` each trace gets an answer in
the format of OSRM's match service, for the programs that read those, with a
route per stretch along the streets (`matchings`) and the place of each point
(`tracepoints`, `null` in the gaps). It comes parsed, as an object; the R and
Python packages give the same as JSON text.

```js
{{#include ../examples/matching.mjs:osrm}}
```

```text
{{#include ../examples/output/matching.txt:57:64}}
```

`geometry` and `drivingSide` are those of
[`drivingDirections()`](driving-directions.md#the-format-of-osrm). A trace on
no street has the code `"NoMatch"`.
