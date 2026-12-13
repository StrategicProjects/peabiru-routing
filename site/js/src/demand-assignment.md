# Loading demand on public transport

[`assignDemand()`](api.md#assignDemand) takes a table of demand, trips
between pairs of points in a period, and loads it on the public transport
of a network: how many passengers each trip pattern carries between
consecutive stops, how many board, alight and transfer at each stop, the
totals of each route, and what became of the demand of each pair. It is
the same function as `assign_demand()` in R and Python, with the same
results.

## What is loaded

There are two methods; this section and the next ones are about the
default, `method: "shortest"`, and [the other](#two-methods) comes after.
The trips of a pair are spread evenly over the departure minutes of the
time window, and the trips of a minute all take the fastest trip that
leaves at that minute: the trip
[`expandedTravelTimeMatrix()`](api.md#expandedTravelTimeMatrix) reports
for it. It is an all-or-nothing assignment per departure minute, and three
things it leaves out matter when reading its loads:

- Vehicles have no capacity in where the demand goes. A segment is
  loaded with every passenger whose fastest trip rides it, however many;
  with `capacity`, the tables also say where the loads exceed what the
  vehicles carry ([below](#load-against-capacity)), without moving anyone,
  and with `capacityLimit: true` those who do not fit are left at the stop
  ([capacity as a limit](#capacity-as-a-limit)).
- Travel times do not change with the loads: no crowding (beyond the
  waits of those left at a full vehicle with `capacityLimit: true`).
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

## The load of each trip

The segments add up all the vehicles of a pattern in the window. To see
which vehicle runs full, ask for the table `trips` with `byTrip: true`
(method `"shortest"` only): one row per trip and segment with passengers.

```js
{{#include ../examples/demand.mjs:trips}}
```

```text
{{#include ../examples/output/demand.txt:33:}}
```

On a timetable, each row is one vehicle: `departure` is its time at
`from_stop_id` (as in `stop_times` of `transitPatterns()`, to which the
rows join by `pattern`, `trip_id` and `stop_sequence`) and `load` the
passengers it carries to the next stop. The trips of the São Paulo sample
all run by frequency: such a trip is a template that vehicles repeat
during each period of `frequencies.txt`, boarded at its expected time
rather than on a given vehicle, so its rows are per period
(`frequency_start`), all the vehicles of the period that the trips of the
window ride together, and `departure` counts from the start of each
vehicle. The load per vehicle of such a trip is not known. The other four
tables are the same with and without `byTrip`.

## Two methods

What was loaded above is `method: "shortest"`, the default: the timetable
decides. The other method, `method: "frequency_share"`, reads the service
of the time window as lines with frequencies, and a traveller follows a
strategy instead of a trip (Spiess and Florian, 1989):

- Each trip pattern with departures in the window is a line. Its frequency
  is the number of its trips that leave their first stop in the window
  (as [`transitSupply()`](api.md#transitSupply) counts them) over the length of the window; its
  times between stops are the means of those of these trips. A trip of
  `frequencies.txt` counts, for each of its periods, the part of the
  period inside the window over its headway.
- At a stop, a traveller boards the first vehicle to come of a set of
  attractive lines, the set that makes the expected time to the
  destination least. The fastest line from the stop is always in it;
  another is when riding it takes less than the expected time, wait
  included, of the better ones together. The wait is 60 s, as at every
  boarding of the other method, plus `waitFactor` times the headway of
  the lines of the set together (0.5 by default: half of it, vehicles
  evenly spaced; 1 for vehicles that come at random).
- The passengers at a stop are shared among its attractive lines in
  proportion to their frequencies.
- The streets, the walks between stops and the limits (`maxWalkTime`,
  `maxRides`, at most 8 here) are those of the other method.
  `maxTripDuration` limits the expected time of the pair.

All the trips of a pair follow one strategy, so in the table of pairs a
pair is whole in `assigned`, in `direct` (the access mode all the way
takes no longer than the expected time of the best strategy) or in
`unassigned`, and its times and rides are expected values: a pair whose
strategy rides one vehicle half of the time and two the other half has
1.5 `rides`.

The same demand by both methods, route by route:

```js
{{#include ../examples/demand.mjs:methods}}
```

```text
{{#include ../examples/output/demand.txt:23:32}}
```

On this sample the two agree closely, as they should: its trips are
frequency-based, which both methods board after the same expected wait,
and almost every pair of stops is served by one line. They part where
lines run in parallel, and for two reasons that pull apart:

- with `"shortest"`, a traveller knows the timetable and takes, at each
  departure minute, the trip that arrives first, so every line that is
  the fastest at some minute gets the demand of that minute, a slow line
  included when it happens to leave next;
- with `"frequency_share"`, a traveller knows only how often each line
  passes, takes the first vehicle of the attractive lines, and never a
  line whose ride is longer than the expected time of the others; among
  the attractive ones the demand follows the frequencies, whichever
  would have arrived first.

## Which method

`"shortest"` suits a service with few departures, which travellers look
up before leaving, and transfers that are timed: it loads each departure
minute on the trip the timetable gives, and its times are those of
[`expandedTravelTimeMatrix()`](api.md#expandedTravelTimeMatrix). `"frequency_share"` suits frequent lines that run in
parallel, where travellers go to the stop and take what comes first; it
depends on the timetable only through the number of departures of each
pattern in the window and their mean times. What it loses is the
timetable itself: a line with
two departures in an hour is a line every 30 minutes whenever they leave,
a connection that the timetable holds is a wait of half a headway like
any other, and a trip that left its first stop before the window does
not count, even if it passes later.

Neither method moves passengers for capacity on its own: vehicles are never
full and travel times do not change with the loads. `capacity` reports the
load against what the vehicles carry, for both methods
([next](#load-against-capacity)); with `"shortest"`, `capacityLimit: true`
also leaves at the stop those who do not fit.

Reference: Spiess, H. and Florian, M. (1989). Optimal strategies: a new
assignment model for transit networks. *Transportation Research Part B:
Methodological*, 23(2), 83-102.
[doi:10.1016/0191-2615(89)90034-9](https://doi.org/10.1016/0191-2615(89)90034-9)

## Load against capacity

`capacity` gives the passengers a vehicle carries: one number for every
route, or a table (an array of rows or an object of columns) with
`capacity` and either `route_id` (and maybe `direction_id`: 0 or 1,
missing or `null` for both directions) or `mode` (`"BUS"`, `"SUBWAY"`,
`"RAIL"`...). A row of a route and direction comes before one of the
route, which comes before one of its mode. With it, the rows of
`segments` and `trips` gain `capacity` and `load_factor`, and those of
`routes` gain `max_load_factor` and the two stops where it is; `stops`
and `pairs` do not change, nor do the other fields.

Where the demand goes does not change either: the loads are what
travellers would choose with room for all, and a `load_factor` above 1
says where they would not fit. Nobody is left at the stop, sent to
another line or slowed down by a full vehicle, unless the capacity is a
limit ([below](#capacity-as-a-limit)).

```js
{{#include ../examples/demand.mjs:capacity}}
```

```text
{{#include ../examples/output/demand.txt:39:46}}
```

`load_factor` is `load / capacity`, and `capacity` is the vehicle's
capacity times the vehicles that the load is spread over:

- With `"shortest"`, on a segment: the vehicles of the pattern that leave
  its first stop between the first and the last vehicle with passengers
  there, those in between without passengers included. A row of `trips`
  of a timetable is one vehicle. The vehicles of a period of a
  frequency-based trip are one per headway from the start of the period,
  and a passenger boarded at an expected time is on the vehicle of the
  headway its departure falls in: the period counts its vehicles from the
  first to the last with passengers there, those in between included, a
  whole number of them (above, the 6 vehicles of 80 passengers, 480 in
  all, of the period from 14:00 of `2002-10` at `spo_gtfs:6714596`).
- With `"frequency_share"`, on every segment of a pattern: its departures
  in the window, as its frequency counts them.
- `max_load_factor` is the largest, over the pairs of consecutive stops
  of the route and direction, of the load of its patterns there over
  their capacity there.

A route without a capacity (a table that leaves it out) has the new
columns `null`, never zero, and so does a segment whose vehicles include
one without. The table's `route_id` must be routes of the network; a
capacity must be a positive number.

### Capacity as a limit

With `capacityLimit: true` (method `"shortest"`), a vehicle takes no more
than its capacity. The trips are first loaded as above; the vehicles are
then followed in time order. At each departure from a stop, the
passengers on board keep their places, and the room left goes to those
who want to board in the order they reached the stop (those who reached
it at the same moment share it in proportion to their number). Those left
behind go on from that stop at that moment by the fastest trip the
timetable then offers, never on a vehicle that refused them: a later
vehicle of the same line, another line (with a walk to another stop if
need be), or a walk to the destination, with at most `maxRides`
vehicles in the whole trip. They do not foresee crowding and can be
refused again. Those who cannot arrive within `maxTripDuration` of
their departure are `not_served`; the rides they made stay in the loads.

A trip of a timetable is one vehicle. The vehicles of a period of a
frequency-based trip are counted one per headway from the start of the
period: a passenger boarded at an expected time is on the vehicle of the
headway the departure falls in, a boarding there is decided at its own
moment, when the vehicle has room on every segment of the ride, and the
next vehicle of the line comes a headway later. Vehicles without a
capacity take everyone.

The rows of `segments`, `stops`, `routes` and `trips` end with
`denied_boardings`, the boardings refused for lack of room (a traveller
refused twice counts twice), and `denied_travellers`, the travellers
refused there, each counted once however many vehicles refused it: at the
boarding of the segment, at the stop, by the vehicles of the route and
direction, by the trip (the vehicles of the period) at `from_stop_id`. It
is at most `denied_boardings`, and equal where nobody was refused twice. A
traveller refused at two stops counts at both stops and once in `pairs`:
over the stops, `denied_travellers` adds up to the `denied` of `pairs`
plus, for each traveller, the stops after the first where it was refused.
Those of `pairs` end with `denied` (the trips refused at least once),
`not_served` (part of `assigned`) and `extra_time`, the mean minutes the
trips served took beyond their trip without the limit. The five times of
`pairs` are then means over the trips served, as travelled. Here with
smaller vehicles, so that some are full:

```js
{{#include ../examples/demand.mjs:limit}}
```

```text
{{#include ../examples/output/demand.txt:47:52}}
```

When nobody is refused the tables are those without the limit, the new
columns at 0 (the vehicles of frequency periods are counted the same way
with and without the limit). Otherwise they are added up again from
the trips, so the loads of pairs never refused can differ from those
without the limit in the last digits. Every boarding comes after the
moment it is decided, so one pass in time order gives the result, whatever
the workers; the time grows with the travellers refused, each of whom is
routed again.

The vehicles are followed over all the demand at once, so with
`capacityLimit` the call runs on one worker (or inline), whatever
`nThreads`.

## Size, time and workers

Each origin is searched once for all its destinations, so the time grows
with the number of origins that have demand, not with the number of pairs.
Origins and destinations can be the same table of zones; points without
demand cost nothing. With `method: "frequency_share"` each destination is
worked out once for all its origins, so the time grows with the number of
destinations that have demand.

On a network with workers, `assignDemand()` shares the origins with
demand (with `"frequency_share"`, the destinations) among them, as the
routing functions share their origins: each worker works out the loads of
a contiguous share, and one of them adds the shares up in the order of
the origins (or destinations), the order in which a single worker adds
them. The tables are therefore the same to the last digit whatever the
number of workers, and the same as in R, Python and on the command line.
`nThreads` limits the workers the call uses; the call does not block the
calling thread, and `signal` stops it. A network of a scenario
(`applyTransitScenario()`) has workers of its own and is shared out in
the same way.
