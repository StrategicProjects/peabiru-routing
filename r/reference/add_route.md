# New stops, new routes and trips sent another way

Modifications of a public transport scenario that change the lines of a
network, to give to
[`apply_transit_scenario()`](apply_transit_scenario.md) alone or in a
list with others ([`scale_frequency()`](scale_frequency.md),
[`remove_trips()`](scale_frequency.md),
[`adjust_speed()`](scale_frequency.md)): `add_stops()` adds stops,
`add_route()` adds a route that runs every so many minutes along a list
of stops, and `reroute()` sends trips of a route another way between two
of their stops. They only describe the change: the stops, routes and
streets are looked up when the scenario is applied, and what cannot be
done is an error that says which modification and why.

## Usage

``` r
add_route(
  route_id,
  stops,
  headways,
  speed = NULL,
  times = NULL,
  route_short_name = NULL,
  mode = "BUS",
  direction_id = NULL,
  dwell = 0,
  service_id = NULL
)

add_stops(stops)

reroute(
  route_id,
  from_stop_id,
  to_stop_id,
  via = NULL,
  speed = NULL,
  times = NULL,
  dwell = 0,
  direction_id = NULL,
  pattern = NULL,
  trip_id = NULL,
  start = NULL,
  end = NULL
)
```

## Arguments

- route_id:

  For `add_route()`, a string, the id of the new route. For `reroute()`,
  a character vector, the 'GTFS' `route_id` of the routes.

- stops:

  For `add_stops()`, a data frame with one row per new stop: `stop_id`
  (character), `lat` and `lon` (numeric, WGS 84) and, if wanted,
  `stop_name`. For `add_route()`, a character vector: the stops the
  route calls at, in order (as `"<feed>:<stop_id>"`, the `stop_id` of
  [`transit_patterns()`](transit_patterns.md), or the id of a stop added
  by `add_stops()`), at least two.

- headways:

  A data frame with one row per period of the day: `start` and `end`
  (strings `"HH:MM"` or `"HH:MM:SS"`; hours can pass 24; `end` not
  included) and `headway` (seconds, above 0). The periods must not
  overlap.

- speed:

  A positive number, in km/h. Give `speed` or `times`.

- times:

  An integer vector, the seconds of each stretch between two stops in a
  row (above 0): one fewer than the stops of `add_route()`; for
  `reroute()`, one more than the stops of `via`.

- route_short_name:

  A string, the short name of the new route. `NULL`, the default, for
  none.

- mode:

  A string, the mode of the new route: `"BUS"` (the default), `"TRAM"`,
  `"SUBWAY"`, `"RAIL"`, `"FERRY"`, `"CABLE_CAR"`, `"GONDOLA"` or
  `"FUNICULAR"`.

- direction_id:

  `0` or `1`. For `add_route()`, the 'GTFS' `direction_id` of the new
  trip (`NULL`, the default, for none). For `reroute()`, only the trips
  with this `direction_id` (`NULL` for both).

- dwell:

  A whole number of seconds, from 0 (the default): the time the trips
  stand at each stop in between.

- service_id:

  A string, the 'GTFS' `service_id` of a service of the network. `NULL`,
  the default, for every day.

- from_stop_id, to_stop_id:

  Strings, the stops where the new way starts and ends.

- via:

  A character vector, the stops the trips call at between the two, in
  order. `NULL`, the default, for none.

- pattern, trip_id, start, end:

  Which trips: see [`scale_frequency()`](scale_frequency.md).

## Value

An object of class `peabiru_transit_modification`, to give to
[`apply_transit_scenario()`](apply_transit_scenario.md) (alone or in a
list with others).

## `add_stops()`

The new stops are linked to the streets as the stops of a 'GTFS' feed
are when a network is built (to the nearest street that can be walked,
within 1.6 km), after the stops the network has and in the order given,
and the transfers and the walking times around them are found as in a
build. A stop that cannot be linked is an error that names it. The stops
have no service until a route calls at them: give `add_stops()` before
the `add_route()` or `reroute()` that uses them, in the same list or in
an earlier scenario.

A `stop_id` is taken as written and must not be one the network has
(those are `"<feed>:<stop_id>"`, as in
[`transit_patterns()`](transit_patterns.md)). The network of the
scenario has its own copy of the streets, so applying it takes longer
and more memory than the other modifications. New stops cannot be added
to a network built with elevation (a `.tif` file).

## `add_route()`

Adds one pattern of a new route: a trip that leaves the first stop every
`headway` seconds in each period of `headways`, as an entry of
`frequencies.txt` with `exact_times = 0` (the routing functions take the
departures as unknown within the headway). `route_id` must not be a
route of the network. For the way back, give a second `add_route()` with
the same `route_id`, the stops in the other order and the other
`direction_id` (both with `direction_id`, the same `mode` and
`route_short_name`).

The trip runs on the days of `service_id`, a service of the network (as
in the `trips` table of [`transit_patterns()`](transit_patterns.md)). By
default it runs every day from the first to the last date on which the
network has service, on a service named `"peabiru:every_day"` that the
scenario adds;
[`check_transit_availability()`](check_transit_availability.md) then
shows service on every one of those days.

The time of each stretch between two stops is given in `times`
(seconds), or comes from `speed`: the length of the shortest way between
the two stops along the streets that cars may use (one-way streets
respected, turn restrictions not), at `speed` km/h, rounded to the
second and at least 1 second. Two stops without such a way between them
are an error that names them. The trip stands `dwell` seconds at each
stop but the first and the last.

The route is drawn along the same ways on the streets (with `times`,
where there is no way between two stops, along a straight line), so that
[`transit_network_to_sf()`](transit_network_to_sf.md), the geometries of
[`detailed_itineraries()`](detailed_itineraries.md) and the distances of
[`transit_patterns()`](transit_patterns.md),
[`transit_supply()`](transit_supply.md) and
[`assign_demand()`](assign_demand.md) work as for a route of a feed.
Passengers can board and leave at every stop. The route has the agency
of the routes that call at its stops when they share one.

## `reroute()`

The trips are chosen as in [`scale_frequency()`](scale_frequency.md)
(`route_id`, then `direction_id`, `pattern`, `trip_id`, `start` and
`end`), among the patterns that call at `from_stop_id` and later at
`to_stop_id`. From the first call at `from_stop_id` to the next call at
`to_stop_id`, the stops in between are replaced by those of `via` (none,
by default: the trips go from one to the other without stopping). The
times up to the departure from `from_stop_id` are kept; the new
stretches take `times` or the time `speed` gives (as in `add_route()`),
with `dwell` seconds at each stop of `via`; and the times from
`to_stop_id` on are shifted by what was gained or lost, with the time
the trip stood there kept.

The chosen trips move to a new pattern of the route, added after the
patterns the network has (or to the pattern of the route that has those
stops already). The old pattern stays, with the trips that were not
chosen: those of other times of day keep the old way. A trip of
`frequencies.txt` whose periods are only in part inside `start` and
`end` is split in two: the trip itself keeps the periods outside on the
old way, and a trip named `"<trip_id>:r1"` has the periods inside on the
new one. The new pattern is drawn along the old line up to
`from_stop_id` and after `to_stop_id`, and along the streets in between.

## See also

Other transit scenario functions:
[`apply_transit_scenario()`](apply_transit_scenario.md),
[`scale_frequency()`](scale_frequency.md)

## Examples

``` r
data_path <- system.file("extdata/spo", package = "peabiru")
network <- build_network(data_path, n_threads = 2)

# the stops of bus route 2002-10
stops <- transit_patterns(network)$pattern_stops
stops <- stops$stop_id[stops$pattern == 0]

# a new stop on a street the route does not pass
new_stop <- add_stops(data.frame(stop_id = "new:1", lat = -23.54365,
                                 lon = -46.63264, stop_name = "New stop"))
# a new route from the first stop of 2002-10 to its last by the new
# stop, every 10 minutes in the morning and every 20 until the evening,
# at 20 km/h
line <- add_route(
  "N1", c(stops[1], "new:1", stops[22]),
  headways = data.frame(start = c("06:00", "09:00"),
                        end = c("09:00", "20:00"),
                        headway = c(600, 1200)),
  speed = 20, route_short_name = "N1"
)
# in the afternoon the trips of 2002-10 go from their third stop to
# their sixth by the new stop
way <- reroute("2002-10", stops[3], stops[6], via = "new:1",
               times = c(90, 120), dwell = 15, start = "12:00", end = "18:00")

scenario <- apply_transit_scenario(network, list(new_stop, line, way))
transit_scenario_summary(scenario)
#> # A tibble: 3 × 10
#>   modification type      route_id  factor patterns stops_added trips_before
#>          <int> <chr>     <chr>      <dbl>    <int>       <int>        <int>
#> 1            1 add_stops ""            NA        0           1            0
#> 2            2 add_route "N1"          NA        1           0            0
#> 3            3 reroute   "2002-10"     NA        1           0            0
#> # ℹ 3 more variables: trips_after <int>, departures_before <dbl>,
#> #   departures_after <dbl>

# the new route in the tables
tables <- transit_patterns(scenario, stop_times = TRUE)
tables$pattern_stops[tables$pattern_stops$pattern == 36, ]
#> # A tibble: 3 × 6
#>   pattern stop_sequence stop_id            pickup dropoff shape_dist
#>     <int>         <int> <chr>              <lgl>  <lgl>        <dbl>
#> 1      36             1 spo_gtfs:800016549 TRUE   TRUE            0 
#> 2      36             2 new:1              TRUE   TRUE         1112.
#> 3      36             3 spo_gtfs:800015053 TRUE   TRUE         1610.
tables$stop_times[tables$stop_times$trip_id == "N1:1", ]
#> # A tibble: 3 × 5
#>   trip_id pattern stop_sequence arrival departure
#>   <chr>     <int>         <int>   <int>     <int>
#> 1 N1:1         36             1       0         0
#> 2 N1:1         36             2     200       200
#> 3 N1:1         36             3     290       290
```
