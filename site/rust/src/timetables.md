# Timetables, supply and demand

These functions read the timetable of a network as tables and count what
it offers and what it carries (the packages' `transit_patterns()`,
`transit_supply()`, `transit_vehicles()`, `assign_demand()`,
`save_network()` and `load_network()`):

| Function | What it gives |
|---|---|
| `transit_patterns(network, stop_times)` | the timetable as tables: `patterns`, `pattern_stops`, `trips`, `frequencies`, and `stop_times` when asked |
| `transit_supply(network, date, &SupplyParams)` | per route and direction (or per pattern, or per route) and time band: trips, headways, running times, vehicle-hours and vehicle-kilometres, cycle time and vehicles |
| `transit_vehicles(network, date, &VehiclesParams)` | the vehicles that run the trips of a date: the trips of each vehicle, the vehicles in service along the day, and a summary per route |
| `assign_demand(network, origins, destinations, demand, &AssignParams)` | a table of demand loaded on public transport: passengers per segment, per stop, per route and per pair |
| `network.save(path)`, `Network::load(path)`, `to_bytes()`, `from_bytes()` | a built network kept in a file and read back without building it again |

## The timetable as tables

A pattern is a sequence of stops that some trips of a route call at. Patterns
are numbered from 0, and `stop_sequence` is the position of a stop in its
pattern, from 1. The same numbers are in the rides of
`detailed_itineraries()` and `trip_options()` with `ride_details`, and in
the segments of `assign_demand()`, so that the stops in between come from
a join with `pattern_stops`. Trips that run by frequency have their periods
in `frequencies`.

## Supply and fleet

`transit_supply()` counts a trip in the band in which it leaves its first
stop. `SupplyParams::by` chooses the rows: a route and direction (the
default), a pattern, or a route. A route whose trips have no `direction_id`
has both directions in one row, which halves its headway;
`TransitSupply::direction_note()` says how many such routes there are.

The `vehicles` of `transit_supply()` are an estimate from the cycle time
and the headway. `transit_vehicles()` chains the trips of the day instead:
those of a GTFS `block_id` stay together, and the others follow one
another when the next trip leaves from the stop where the last one ended,
after `layover` seconds. Read the count between two numbers: with
`terminal_radius` 0 (the default) a vehicle only goes on from the very same
stop, which counts too many vehicles where a terminal has several stops;
with a radius it may go on from any stop within it, which counts too few
when the radius joins stops that are not one terminal.

## Demand loaded on public transport

`demand` has one row per pair, `(origin, destination, trips)`, the first
two being positions in `origins` and `destinations`. The trips of a pair
are spread over the departure window, and each ends in one of three
columns of `pairs`: `assigned` (on public transport), `direct` (the street
mode alone is as fast) or `unassigned` (nothing within the limits).

`AssignParams::method` chooses how the trips are sent:

- `AssignMethod::Shortest` (the default) reads the timetable: the trips of
  each minute of the window take the fastest trip of that minute. On
  frequency trips the wait is the expected one, half the headway after the
  60 s of every boarding.
- `AssignMethod::FrequencyShare` reads only the frequency of each line in
  the window: at each stop the traveller boards the first vehicle to come
  among the lines worth waiting for, and the passengers are shared among
  those lines in proportion to their frequencies (the optimal strategy of
  Spiess and Florian, 1989, <https://doi.org/10.1016/0191-2615(89)90034-9>).
  `wait_factor` is the share of the combined headway that is waited (0.5
  by default).

With `AssignParams::by_trip` the result has a fifth table,
`DemandAssignment::trips`: the passengers of each trip between consecutive
stops, with the trip's departure from the stop. A trip of the timetable is
one vehicle; a frequency trip has one row per period, all the vehicles of
the period together. Summed over the trips the loads are those of
`segments`. It is a table of `AssignMethod::Shortest` only: asking for it
with `FrequencyShare` is an error, as no passenger is on a given trip
there.

The first follows timed transfers and suits services with few departures;
the second suits corridors where several frequent lines run together.
Neither moves passengers for vehicle capacities on its own: the loads are
what the travellers would choose with room for all, unless the capacity is
a limit (below, `Shortest` only).

### Load against capacity

`AssignParams::capacity` gives the passengers a vehicle carries:
`VehicleCapacity::Uniform(c)` for every route, or
`VehicleCapacity::Rules` with `CapacityRule::Route` (a `route_id`, and a
`direction_id` or none for both directions) and `CapacityRule::Mode`
rows. A route and direction comes before a route, which comes before a
mode. With it, `segments` and `trips` gain `capacity` and `load_factor`
(`Some` columns), and `routes` gains `max_load_factor` and the two stops
where it is; `stops` and `pairs` do not change, nor does where the demand
goes. A `load_factor` above 1 says where the travellers would not fit;
nobody is left at the stop, sent to another line or slowed down (unless
`capacity_limit`, below).

The capacity of a row is the vehicle capacity times the vehicles the load
is spread over. With `Shortest`, on a segment, the vehicles of the pattern
that leave its first stop between the first and the last vehicle with
passengers there, the empty ones in between included; a timetable trip
is one vehicle. A frequency period has one vehicle per headway from its
start, and a passenger boarded at an expected time is on the vehicle of
the headway its departure falls in: the period counts its vehicles from
the first to the last with passengers there, the empty ones in between
included, a whole number (with and without the limit). With `FrequencyShare`, on every segment
of a pattern, its departures in the window as its frequency counts them.
A route without a capacity has `None` in the new columns, never zero; a
`route_id` that is not a route of the network, a capacity that is not a
positive number and a key given twice are errors. Without capacity the
tables are as before and nothing more is computed.

### Capacity as a limit

With `AssignParams::capacity_limit` (and a `capacity`; `Shortest` only,
an error otherwise) a vehicle takes no more than its capacity. The trips
are loaded as without the limit, then the vehicles are followed in time
order: at each departure from a stop those on board keep their places and
the room left goes to those who want to board, first come first served
(those who came at the same moment share it in proportion). Those left
behind are routed again from that stop at that moment, never on a vehicle
that refused them, with the rides they have left of `max_rides`; those who
cannot arrive within `max_trip_duration` of their departure are not
served. A timetable trip is one vehicle; a frequency period has one
vehicle per headway from its start, and a passenger boarded at an
expected time is on the vehicle of the headway the departure falls in.
Every boarding comes at least a minute after the moment it is decided, so
one pass in time order is exact and does not depend on `n_threads`.

`segments`, `stops`, `routes` and `trips` gain `denied_boardings` (the
boardings refused; a traveller refused twice counts twice) and
`denied_travellers` (the travellers refused there, each counted once: at
the boarding of the segment, at the stop, by the vehicles of the route and
direction, by the trip at `from_stop_id`; at most `denied_boardings`; a
traveller refused at two stops counts at both, and once in `pairs`), and
`pairs` gains `denied`, `not_served` (part of
`assigned`) and `extra_time` (mean minutes beyond the trip without the
limit); the five means of `pairs` are then those of the trips served.
When nobody is refused the tables are those without the limit, the new
columns at 0. The parts of `unstable::assign_demand_part` refuse the
limit: the vehicles are followed over all the demand at once.

## A saved network

`Network::save()` writes the network to a file, and `Network::load()`
reads it back: the outputs of the two networks are the same, and reading
takes a small part of the time of a build. The file holds the streets, the
timetable and a scenario's summary, not the contraction hierarchies, which
are made again when needed. A file is read only by a version that writes the same
format; another is refused with an error that says to build the network
again. The file is written beside its destination and renamed, so a save
that fails leaves the file that was there.

## Example

```rust,ignore
{{#include ../../../crates/peabiru-core/examples/planning.rs}}
```

On the São Paulo sample:

```text
36 patterns, 860 stops in patterns, 36 trips, 704 frequency periods
route 2002-10: 32 trips, a departure every 5.6 min, 25.6 vehicle-hours
route 2105-10: 15 trips, a departure every 11.4 min, 27.0 vehicle-hours
route 2105-10: 12 trips, a departure every 15.3 min, 22.2 vehicle-hours
884 vehicles for 7948 trips, at most 535 at the same time
Shortest: 2843 trips on public transport, 4177 direct, 0 unassigned; 3280 boardings on 7 routes
  the busiest segment: route METRÔ L1, spo_gtfs:19000 to spo_gtfs:18868, 557 passengers
FrequencyShare: 2870 trips on public transport, 4150 direct, 0 unassigned; 3320 boardings on 7 routes
  the busiest segment: route METRÔ L1, spo_gtfs:19000 to spo_gtfs:18868, 560 passengers
the fullest trip: METRÔ L1-1 (period from 14:00), spo_gtfs:19000 to spo_gtfs:18868, 495 passengers
the route fullest for its vehicles: 2002-10, spo_gtfs:6714596 to spo_gtfs:8010197, load factor 0.33
saved in 1.4 MB; the network read back has the same trips: true
```
