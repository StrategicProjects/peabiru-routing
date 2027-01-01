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
{{#include ../examples/output/directions.txt:1:19}}
```

As in [Detailed itineraries](itineraries.md), points are paired row by row
unless `allToAll: true`, and the result is a GeoJSON `FeatureCollection` with
one line per maneuver or, with `dropGeometry: true`, an array of rows. Pairs
without a car trip have none. A row:

```js
{{#include ../examples/directions.mjs:row}}
```

```text
{{#include ../examples/output/directions.txt:20:38}}
```

`type` and `modifier` are words of a fixed list, those of the route steps of
[OSRM](https://project-osrm.org), to write the instructions from in any
language; the columns are described in
[`ManeuverRow`](api.md#ManeuverRow), and what gets a maneuver and what does
not in [`drivingDirections()`](api.md#drivingDirections).

The way is the fastest one. Each point meets the nearest street that a car may
use, one-way streets included but not motorways, tunnels and covered ways, and
the car leaves a one-way street, or arrives by it, in its direction. An origin
whose nearest place on a street is a junction is at the junction: the car
leaves by any of the streets there, whichever serves the trip best. When no
trip gets to the one-way street of a destination within the time limits, the
destination meets the nearest street with two ways instead.
`detailedItineraries()` and the travel time matrices leave the one-way streets
out: their points meet the nearest street with two ways. Where both points of a
pair meet the same streets by either rule, and the origin is not at a junction,
the way is that of `detailedItineraries()` with `mode: "CAR"`; near one-way
streets the two trips can start and end on other streets and take other times,
and from a junction the itinerary, which leaves it along the street that the
point meets, can take longer.

The distances, the durations and the lines are of what is driven: the metres
and the seconds along the streets, from where the origin meets its street to
where the destination meets its own. The way between each point and its street
is in none of them. `detailedItineraries()` and the travel time matrices do
count it, on foot at `walkSpeed`, so their times are longer for points away
from a street. `maxTripDuration` is a limit for the time driven here, and for
that longer time in them.

For the directions along a GPS trace or a line, see
[Map matching](map-matching.md).

## Large networks

The search for a car trip goes over much of the network when the trip is long.
A network built with `carHierarchy: true` has its car trips prepared, and finds
them by looking at some hundreds of places:

```js
{{#include ../examples/directions.mjs:hierarchy}}
```

```text
{{#include ../examples/output/directions.txt:47}}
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
read in about a second and take 1.1 GB, or half of it as below.

`detailedItineraries()` and `tripOptions()` use it too, for their direct car
trips, and so does `matchTrace()` between points more than 1 km apart. Travel
time matrices, `accessibility()`, `isochrone()` and car trips to and from
public transport do not. A call that changes the speeds of cars
(`newCarspeeds`, `carspeedScale`) searches without it.

### Using the bytes where they are

`loadNetwork()` copies the bytes it is given into the memory of the
WebAssembly module, reads them there and drops the copy, so that it takes room for
both the bytes and the network. The bytes of `toBytes({ mappable: true })`, or
of a file that the R or Python package or the command line saved with
`mappable`, are used where they are, in that one copy:

```js
{{#include ../examples/directions.mjs:mappable}}
```

```text
{{#include ../examples/output/directions.txt:48}}
```

Of the streets of Helsinki, with their names and the hierarchy, in Node 24:

| | `toBytes()` | `toBytes({ mappable: true })` |
|---|---|---|
| Bytes | 98 MB | 117 MB |
| `loadNetwork()` | 170 ms | 18 ms |
| Memory of the module | 218 MB | 118 MB |

Each worker has its own copy. WebAssembly has no way to look at a file without
reading it, as the other packages do, so that all of the bytes are in
memory, and your program's own copy too until it lets go of it. Public
transport, if the network has any, is still read into arrays of its own.

`loadNetwork()` checks only the header of such bytes and the lengths of their
tables. Damaged ones may be loaded, and a call may then give a wrong answer or
end in a `WebAssembly.RuntimeError`, after which peabiru has to be
loaded again: call [`verifyNetwork()`](api.md#verifyNetwork) once on bytes
that were downloaded. It takes 0.2 seconds for Helsinki, on the calling thread.

### Cars alone

`carOnly: true` keeps only the streets a car may use. Any other mode is an
error, as is giving `gtfs`. Car trips take the same time, to the second, as on
a network of all the streets of the same `pbf`. (Where a network also has GTFS
feeds, the stops cut the streets they are on and the time of each part is rounded
up to a whole second, so car trips take longer: 1.5 seconds on average in
Helsinki, and 19, with a minute and a half at most, in Porto Alegre, where they
pass more stops.)

```js
{{#include ../examples/directions.mjs:cars}}
```

```text
{{#include ../examples/output/directions.txt:49}}
```

How much smaller the network is depends on how many of its streets are paths.
The hierarchy is of car trips either way, so that with it a country is only 7
to 20% smaller. As saved with `mappable`:

| Saved network, of all streets and for cars alone | Chile | Argentina | Helsinki |
|---|---|---|---|
| With the car hierarchy | 561 MB, 450 MB | 1.32 GB, 1.23 GB | 117 MB, 65 MB |
| Without it | 318 MB, 213 MB | | 75 MB, 27 MB |

## Tolls, ferries and unpaved streets

A network built with `roadFeatures: true` knows which streets have a toll, which
are unpaved, and the ferries that take cars, which become ways to go. Its
directions say how many metres of each there are, and `avoid` keeps trips off
any of `"toll"`, `"ferry"` and `"unpaved"`:

```js
{{#include ../examples/directions.mjs:roads}}
```

```text
{{#include ../examples/output/directions.txt:50:51}}
```

(No street of the sample has any of the three.) It is a ban, however much longer
the way is. The streets of the two points may have what is avoided, and so may
the fastest way out of a place that has nothing else around it. When there is
still no trip within the time limits, as few as possible are given up, tolls
first and unpaved streets last, and `not_avoided` says which: `"toll"`, or
`"toll;ferry"` for two.

A destination on a one-way street meets the nearest street with two ways instead
only when no trip gets to its own within the time limits, whatever is given up.

[`detailedItineraries()`](api.md#detailedItineraries) takes `avoid` too, with
`mode: "CAR"`, and has the same four properties, of the whole trip. The travel
time matrices, `accessibility()`, `isochrone()`, `tripOptions()` and
`matchTrace()` avoid nothing, but may take the ferries.

Many streets have no tag of their surface in OpenStreetMap, above all in the
countryside. They are taken for unpaved by their class and by how many streets
there are around them, which is a guess:
[`BuildNetworkInput`](api.md#BuildNetworkInput) has the rule.

### Slower on bad surfaces

With `surfaceSpeeds: true` cars are slower on rough paving, cobblestones,
gravel, earth and sand, and no faster than the `smoothness` of a street lets
them, in every function. The values are peabiru's own choice and can be replaced
one by one (see [`SurfaceSpeeds`](api.md#SurfaceSpeeds)):

```js
{{#include ../examples/directions.mjs:surfaces}}
```

```text
{{#include ../examples/output/directions.txt:52}}
```

## The format of OSRM

With `format: "osrm"` each pair gets a route answer in the format of OSRM's
route service, whose steps are the maneuvers, for the programs that read
those. It comes parsed, as an object; the R and Python packages give the
same as JSON text.

```js
{{#include ../examples/directions.mjs:osrm}}
```

```text
{{#include ../examples/output/directions.txt:39:46}}
```

`geometry` is how the lines are written (`"polyline6"`, `"polyline"` or
`"geojson"`) and `drivingSide` the side of the road the steps report. A pair
without a trip has the code `"NoRoute"`. The steps are not always those OSRM
would give for the same way: the differences are listed in
[`drivingDirections()`](api.md#drivingDirections).
