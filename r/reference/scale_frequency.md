# Modifications of a public transport scenario

Each function describes one change to the timetable of a network, to
give to [`apply_transit_scenario()`](apply_transit_scenario.md): more or
fewer departures (`scale_frequency()`), trips taken out
(`remove_trips()`), faster or slower running (`adjust_speed()`). They
only describe the change: the routes, patterns, trips and stops are
looked up when the scenario is applied. New stops, new routes and trips
sent another way are in [`add_route()`](add_route.md).

## Usage

``` r
scale_frequency(
  route_id,
  factor,
  direction_id = NULL,
  pattern = NULL,
  trip_id = NULL,
  start = NULL,
  end = NULL
)

remove_trips(
  route_id,
  direction_id = NULL,
  pattern = NULL,
  trip_id = NULL,
  start = NULL,
  end = NULL
)

adjust_speed(
  route_id,
  factor,
  from_stop_id = NULL,
  to_stop_id = NULL,
  direction_id = NULL,
  pattern = NULL,
  trip_id = NULL,
  start = NULL,
  end = NULL
)
```

## Arguments

- route_id:

  A character vector, the 'GTFS' `route_id` of the routes (as in
  [`transit_patterns()`](transit_patterns.md)). An id that two feeds
  share names the routes of both.

- factor:

  A positive number. For `scale_frequency()`, what the number of
  departures is multiplied by (2: twice the departures, half the
  headway). For `adjust_speed()`, what the speed is multiplied by (1.2:
  20% faster).

- direction_id:

  `0` or `1`: only the trips with this 'GTFS' `direction_id`. `NULL`,
  the default, for both.

- pattern:

  An integer vector: only the trips of these patterns (numbered from 0,
  as in [`transit_patterns()`](transit_patterns.md)), which must be
  patterns of the routes. `NULL`, the default, for all.

- trip_id:

  A character vector: only the trips with these 'GTFS' `trip_id`s, as in
  the feed. `NULL`, the default, for all.

- start, end:

  Strings `"HH:MM"` or `"HH:MM:SS"` (hours can pass 24, for trips after
  midnight of the service day): the time of day the modification is for,
  `end` not included. `NULL`, the default, for no limit on that side.

- from_stop_id, to_stop_id:

  Strings, the stops (as `"<feed>:<stop_id>"`, the `stop_id` of
  [`transit_patterns()`](transit_patterns.md)) where the stretch with
  the new speed starts and ends. Both or neither.

## Value

An object of class `peabiru_transit_modification`, to give to
[`apply_transit_scenario()`](apply_transit_scenario.md) (alone or in a
list with others).

## Which trips

A modification acts on the trips of the routes in `route_id`. The other
arguments narrow them down, one after the other: `direction_id`,
`pattern`, `trip_id` and the time of day from `start` to `end` (`end`
not included). A scheduled trip is in the period when it leaves its
first stop in it. Of a trip of `frequencies.txt`, the part of its
periods inside it is: an entry from 06:00 to 10:00 with
`start = "07:00"` and `end = "09:00"` is changed from 07:00 to 09:00 and
stays as it was before and after. A selection that holds no trip is an
error that says which modification, and at which step it became empty.

The trips are those of every service of the feed: weekdays, Saturdays
and Sundays alike.

## `scale_frequency()`

For trips of `frequencies.txt` the headway of each period is divided by
`factor` and rounded to the second (halves up, at least 1 second).

Scheduled trips are taken group by group: the selected trips of one
pattern and one service, in order of departure. A group of `n` trips
becomes one of `m = round(n * factor)` trips (halves up, at least 1; a
group of a single trip is left as it is). The first and the last
departure of the group stay, and the new departures in between are
spread along the old ones: new trip `j` (from 0) stands at position
`j * (n - 1) / (m - 1)` of the old sequence, and leaves at the time in
that proportion between the two old departures around it (to the second,
halves up). With `m = 1` the single trip stands in the middle. Where the
old trips were evenly spaced so are the new ones, and where they were
denser (a peak) the new ones are denser too. Each new trip runs with the
times between stops of the old trip nearest to it in departure time (the
earlier of two equally near). Of the new trips that follow the same old
trip, the nearest to it keeps its `trip_id` and `block_id`; the others
are named `"<trip_id>:s1"`, `"<trip_id>:s2"`, ... and have no block.

Trips come in whole numbers, group by group, so the departures of a
route are multiplied by about `factor`, not exactly: a group of four
trips gains none with a factor of 1.1, and a short period leaves many
routes with small groups.
[`transit_scenario_summary()`](apply_transit_scenario.md) gives the
trips before and after, which say what was obtained.

A `factor` of 1 changes nothing.

## `remove_trips()`

The selected scheduled trips are taken out. Of a trip of
`frequencies.txt`, the selected part of its periods is taken out, and
the trip when no period is left. A pattern left without trips stays in
the tables of [`transit_patterns()`](transit_patterns.md) (with
`n_trips` 0 and, having no trips to take it from, `direction_id` `NA`),
so that the pattern numbers of the scenario are those of the network it
came from.

## `adjust_speed()`

The running time of the selected trips is divided by `factor`: the time
from the departure from the first stop of the stretch to the arrival at
each stop after it, rounded to the second (halves up). The time a trip
stands at each stop and its departure from the first stop are kept, so
every stop after the start of the stretch is reached earlier (`factor`
above 1) or later. Without `from_stop_id` and `to_stop_id` the stretch
is the whole trip. With them it goes from the first time the pattern
calls at `from_stop_id` to the next time it calls at `to_stop_id`, and
the stops after the stretch are shifted by the time gained or lost in
it; patterns that do not call at the two stops in that order are not
selected.

A trip of `frequencies.txt` whose periods are only in part inside
`start` and `end` is split in two: the trip itself keeps the periods
outside, with the old times, and a trip named `"<trip_id>:a1"` has the
periods inside, with the new ones.

## See also

Other transit scenario functions: [`add_route()`](add_route.md),
[`apply_transit_scenario()`](apply_transit_scenario.md)

## Examples

``` r
# twice the departures of two routes in the morning peak
scale_frequency(c("CPTM L07", "CPTM L10"), 2, start = "06:00", end = "09:00")
#> <peabiru_transit_modification> scale_frequency by 2: route_id CPTM L07, CPTM L10, 06:00:00 to 09:00:00

# one direction of a route, off after 22:00
remove_trips("CPTM L07", direction_id = 1, start = "22:00")
#> <peabiru_transit_modification> remove_trips: route_id CPTM L07, direction_id 1, 22:00:00 to end of the day

# 20% faster on the whole route
adjust_speed("CPTM L07", 1.2)
#> <peabiru_transit_modification> adjust_speed by 1.2: route_id CPTM L07
```
