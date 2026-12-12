# Detailed itineraries

`detailed_itineraries` routes each origin to the destination of the same
index and describes the trips leg by leg, with their lines, as
`detailed_itineraries()` does in R, Python and JavaScript:

```rust,ignore
pub fn detailed_itineraries(
    network: &Network,
    origins: &[(f64, f64)],
    destinations: &[(f64, f64)],
    p: &ItineraryParams,
) -> Result<Vec<Vec<Itinerary>>, RouteError>
```

Origins and destinations pair up (`origins[i]` with `destinations[i]`);
for every origin to every destination, pair the points beforehand (the
packages do it with `all_to_all = TRUE`). The result has one entry per pair,
empty when no trip is found.

- Without public transport (`ItineraryParams::transit_modes` empty, the
  default), the itinerary is the street path by `mode` (walk, bicycle or
  car); the network needs no public transport.
- With public transport, the network must have it (GTFS feeds), `date`
  and `departure_time` are required, and with `shortest_path = true` (the
  default) the result is the faster of the direct street trip and the
  fastest public transport trip over the departure window. With
  `shortest_path = false` the trips come from the multi-criteria router
  (McRAPTOR), one per sequence of routes, up to `suboptimal_minutes` slower
  than the best one; with a `fare_structure` they also carry their fares
  (see [Fares](fares.md)).
- `egress_mode`, the trip limits (`max_walk_time`, `max_bike_time`,
  `max_car_time`, `max_trip_duration`), speeds, `max_rides`, `max_lts` and
  a [scenario](scenarios.md) are set as for the matrices.
- On a network with frequency-based trips (`frequencies.txt`), public
  transport is routed with expected waits and no random draws: see
  [Frequency-based trips](#frequency-based-trips).

An `Itinerary` has its `option` number, departure (`departure_time` as
`HH:MM:SS`), `total_duration` (minutes, one decimal), `total_distance`
(metres), `total_fare` with a fare structure, and its `legs`. Each
`ItineraryLeg` has its `mode` (`WALK`, `BICYCLE`, `CAR`, or the transit
mode of a ride, such as `BUS`), `segment_duration`, `wait`, `expected_wait`
(whether the ride was boarded at an expected time, see below), `distance`,
GTFS `route`, `cumulative_fare`, and its line in `geometry` (`[lon, lat]`
points; `wkt()` gives the WKT text). With `osm_link_ids = true`, street legs
also list their OpenStreetMap way ids and edge indices, and rides their
boarding and alighting stops.

`write_itineraries_csv` writes them as the packages do with `output_dir`:
one CSV file per pair with itineraries.

## Example

```rust,ignore
{{#include ../../../crates/peabiru-core/examples/itineraries.rs}}
```

On the São Paulo sample, whose feed is frequency-based:

```text
pair 0 WALK    22.4 min  1485 m, 63 points in the line
pair 1 WALK    20.8 min  1310 m, 45 points in the line
pair 0 BICYCLE  9.9 min  1290 m, 51 points in the line
pair 1 BICYCLE 13.3 min  1646 m, 64 points in the line
pair 0 CAR      5.1 min  1143 m, 40 points in the line
pair 1 CAR      4.5 min  1588 m, 52 points in the line
pair 0 option 1 at 14:00:00: 22.0 min
  WALK    14.7 min (wait 0.0)   947 m
  SUBWAY   1.9 min (wait 2.0, expected)   553 m METRÔ L1
  WALK     3.4 min (wait 0.0)   201 m
pair 1 option 1 at 14:00:00: 20.8 min
  WALK    20.8 min (wait 0.0)  1310 m
pair 0: 2 alternatives
  option 1 at 14:00:00: 22.4 min, routes []
  option 2 at 14:00:00: 22.0 min, routes ["METRÔ L1"]
pair 1: 1 alternatives
  option 1 at 14:00:00: 20.8 min, routes []
```

The first pair rides the metro, boarded at its expected time: two minutes
after reaching the platform, the minute every ride takes to board and half
of the headway of two minutes. The second is faster on foot. On the Porto
Alegre sample, whose feeds are timetables (a directory with
`poa_osm.pbf`, `poa_eptc.zip`, `poa_trensurb.zip` and
`poa_points_of_interest.csv`, sample data from the r5r project), the public
transport part prints:

```text
pair 0 option 1 at 14:00:00: 15.2 min
  WALK     3.4 min (wait 0.0)   212 m
  BUS      3.2 min (wait 1.6)  2178 m R41
  WALK     6.9 min (wait 0.0)   411 m
pair 1 option 1 at 14:04:00: 36.6 min
  WALK     3.6 min (wait 0.0)   206 m
  BUS      4.1 min (wait 1.4)  1656 m 255
  WALK     0.4 min (wait 0.0)    21 m
  BUS     14.8 min (wait 1.6)  5684 m 188
  WALK    10.8 min (wait 0.0)   645 m
pair 0: 127 alternatives
  option 1 at 14:00:00: 21.7 min, routes []
  option 2 at 14:09:26: 15.7 min, routes ["R41"]
  option 3 at 14:02:38: 16.6 min, routes ["165"]
pair 1: 183 alternatives
  option 1 at 14:00:00: 92.4 min, routes []
  option 2 at 14:05:51: 49.0 min, routes ["165"]
  option 3 at 14:05:51: 49.7 min, routes ["188"]
```

The alternatives start with the direct walk (no routes); their departure
times are the ones McRAPTOR samples in the window.

## Frequency-based trips

A feed may give a trip by frequency (a vehicle every 10 minutes from 6:00
to 9:00, in GTFS `frequencies.txt`) rather than by timetable. Such a trip
has no departure to wait for, so on a network that has any of them
(`TransitLayer::has_frequencies`) public transport itineraries are routed
with *expected* waits, by the search of [`trip_options`](trip-options.md),
and with no random draws:

- A vehicle of a frequency-based trip is boarded at its expected time: a
  minute (the minimum time to board, as for any ride) plus half the headway
  after the traveller reaches the stop, or half a headway after the period
  starts if that is later, as long as that is within the period. The ride
  then takes the times of the trip.
- Where `exact_times` is 1, the departures are scheduled ones (`start_time`,
  `start_time + headway_secs`, ... before `end_time`), boarded as those of
  any scheduled trip; the trips with timetables of the same network are
  boarded as ever.
- With `shortest_path` the itinerary is the fastest option of `trip_options`
  on total time over the departure minutes of the window (within `max_fare`
  with a fare structure). Without it, the alternatives are the trip by the
  street mode alone and the fastest trip of each departure minute (with a
  fare structure, the trips of each minute that no other beats on both time
  and fare), one per sequence of routes, in the same order. Trips slower
  than the best of their minute are not kept, so `suboptimal_minutes` above
  0 is an error.
- Turn restrictions are read as OpenStreetMap states them, so no pair
  depends on the searches that ran before.

Every other parameter works as on a network of timetables: the modes of
access and egress, the limits, `max_rides`, fares, `osm_link_ids` and a
scenario.

`ItineraryLeg::expected_wait` is true for a ride boarded at an expected
time: its `wait` is the expected one, and it starts at an expected time,
not at a timetabled departure. The `trip_id` of such a ride is the trip of
`frequencies.txt` that gives its times. `detailed_itineraries_noted` also
returns `ItineraryNotes::expected_waits` (with `expected_wait_note()`, the
sentence the packages show once per call), and
`ItineraryColumns::expected_wait` adds the column, after `wait`, to the
files of `write_itineraries_csv_with`. The result is the same on every
call and with any number of threads. The travel time matrices of the same
network draw departures at random (Monte Carlo) and report percentiles of
the travel times they find, so their times need not equal an itinerary's
total.

## Trip options

To see every trip worth considering between two points, faster or cheaper, with fewer transfers or less walking, and not only the fastest one, see `trip_options`, peabiru's own multi-criteria planner: [Trip options](trip-options.md).
