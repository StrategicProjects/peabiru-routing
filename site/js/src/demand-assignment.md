# Loading demand on public transport

[`assignDemand()`](api.md#assignDemand) takes a table of demand, trips
between pairs of points in a period, and loads it on the public transport
of a network: how many passengers each trip pattern carries between
consecutive stops, how many board, alight and transfer at each stop, the
totals of each route, and what became of the demand of each pair. It is
the same function as `assign_demand()` in R and Python, with the same
results.

## What is loaded

The trips of a pair are spread evenly over the departure minutes of the
time window, and the trips of a minute all take the fastest trip that
leaves at that minute: the trip
[`expandedTravelTimeMatrix()`](api.md#expandedTravelTimeMatrix) reports
for it. It is an all-or-nothing assignment per departure minute, and three
things it leaves out matter when reading its loads:

- Vehicles have no capacity. A segment is loaded with every passenger
  whose fastest trip rides it, however many.
- Travel times do not change with the loads: no crowding, no queue to
  board.
- The passengers of a pair are not divided among lines that would serve
  them about as well. Two lines share the demand of a pair only as far as
  each is the fastest at some departure minute, so of two lines along the
  same street the loads can sit on one.

Where the fastest trip of a minute rides no vehicle (walking all the way
is as fast or faster), the trips of that minute are `direct` and load
nothing; where there is no trip within the limits (`maxTripDuration`,
`maxWalkTime`, `maxRides`), they are `unassigned`.

On a network with frequency-based trips (`frequencies.txt`), as the sample
of São Paulo used here, nothing is drawn at random: a vehicle is boarded
after its expected wait, half a headway, as in
[`tripOptions()`](trip-options.md), so the result is the same every time
and there is no `seed`.

## An example

The demand is a table with `from_id`, `to_id` and `trips`, as an array of
rows or an object of columns; the ids are those of the points. Here, from
every sample point to every other, as many trips as a made-up rule gives:

```js
{{#include ../examples/demand.mjs:setup}}
```

```text
{{#include ../examples/output/demand.txt:1:1}}
```

The table of pairs has one row per row of the demand, and tells what
became of it. `travel_time`, `rides`, `wait_time`, `walk_time` and
`ride_time` are means over the assigned trips, in minutes (`null` where
nothing is assigned):

```js
{{#include ../examples/demand.mjs:pairs}}
```

```text
{{#include ../examples/output/demand.txt:2:6}}
```

## Loads along a line

The table of segments has one row per trip pattern and pair of consecutive
stops with passengers. `pattern` and `stop_sequence` are those of the
table `pattern_stops` of [`transitPatterns()`](network.md), so joining the
two gives the load along a pattern, stop by stop, with the segments nobody
rides as well. For the pattern with the most passenger-segments:

```js
{{#include ../examples/demand.mjs:line}}
```

```text
{{#include ../examples/output/demand.txt:7:13}}
```

The load of a row is that of the segment that starts at its stop and ends
at the next one, so the last stop of a pattern has none. It is the
passengers of the whole time window, all the vehicles of the pattern
together: divide by the departures of the pattern in the window (from
[`transitSupply()`](api.md#transitSupply)) for a mean load per vehicle.

## Stops and routes

```js
{{#include ../examples/demand.mjs:stops-routes}}
```

```text
{{#include ../examples/output/demand.txt:14:21}}
```

`transfers_in` are the boardings that follow another ride and
`first_boardings` those that start a trip. `max_load` is the largest load
of the route and direction between two consecutive stops, its patterns
added up where they run between the same two stops, and
`max_load_from_stop_id` and `max_load_to_stop_id` say where. `passenger_km`
needs the length of the segments (`shape_dist` of `pattern_stops`), and is
`null` where a pattern with passengers has none.

The tables add up, to the rounding of sums of floating-point numbers:

```js
{{#include ../examples/demand.mjs:sums}}
```

```text
{{#include ../examples/output/demand.txt:22:22}}
```

## Size, time and workers

Each origin is searched once for all its destinations, so the time grows
with the number of origins that have demand, not with the number of pairs.
Origins and destinations can be the same table of zones; points without
demand cost nothing.

Unlike the routing functions, `assignDemand()` does not share the origins
among the workers of the network: one worker (or the calling thread, on a
network without workers) works the whole table out, so that the sums are
added in one order and the tables are the same on any network, and the
same as in R, Python and on the command line. `nThreads` is checked and
has no effect; on a network with workers the call does not block the
calling thread, and `signal` stops it.
