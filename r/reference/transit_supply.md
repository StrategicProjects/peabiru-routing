# Supply of public transport by route and time band

What the timetable of a network offers on a date: for each route and
direction (or route, or trip pattern) and each time band, the number of
trips, the headways, the running times, the length and speed of the
line, the vehicle-hours and vehicle-kilometres, and a planning estimate
of the cycle time and of the vehicles needed to keep the headway. It
reads the timetable the network routes on, so the 'GTFS' feeds do not
have to be read a second time with another tool.

## Usage

``` r
transit_supply(
  network,
  date,
  time_bands = NULL,
  by = c("route_id", "direction_id"),
  layover = 600
)
```

## Arguments

- network:

  A network built with [`build_network()`](build_network.md).

- date:

  The date: a `Date` or a string in "YYYY-MM-DD" format.

- time_bands:

  The time bands: a data frame with the character columns `start` and
  `end`, or a list of character vectors of length 2 (start, end), with
  times of day as `"HH:MM"` or `"HH:MM:SS"`. A band holds its start and
  not its end; times can pass `"24:00"`, as 'GTFS' times do after
  midnight; bands must not overlap. `NULL` (the default) is the whole
  service day in one band: from 00:00 to 24:00, stretched to whole hours
  to hold every departure when some are outside it.

- by:

  What a row is the supply of: `c("route_id", "direction_id")` (the
  default), `"route_id"` or `"pattern"` (the trip patterns of
  [`transit_patterns()`](transit_patterns.md)).

- layover:

  Seconds a vehicle stands at each end of a round trip, in `cycle_time`.
  Defaults to 600.

## Value

A table with one row per group and band with at least one trip, by group
(routes in the order of the network, directions 0, 1 and then `NA`; or
patterns) and band:

- `pattern` (with `by = "pattern"`: the pattern's number, from 0),
  `route_id` (as in the feed), `route_short_name`, `mode` (`"BUS"`,
  `"RAIL"`, `"SUBWAY"`, ...) and `direction_id` (with the default `by`:
  0, 1, or `NA` for the trips without one);

- `band` (its position in `time_bands`, from 1), `band_start` and
  `band_end` (seconds after midnight);

- `trips`, `first_departure` and `last_departure` (seconds after
  midnight of the service day, above 86400 past midnight);

- `headway_mean` and `headway_max`: seconds between consecutive
  departures in the band (the mean is the last departure minus the first
  over the trips minus one); `NA` with fewer than two trips;

- `running_time_median`, `running_time_p10` and `running_time_p90`:
  seconds from the departure from the first stop to the arrival at the
  last;

- `distance`: metres of the line of the trips' pattern (the `shape_dist`
  of its last stop in [`transit_patterns()`](transit_patterns.md)), the
  mean over the trips when they are of several patterns; `NA` when the
  line of one of them cannot be measured;

- `speed_kmh`: `distance` over the median running time;

- `vehicle_hours`: hours of the trips added up; `vehicle_km`: kilometres
  of the trips added up (`NA` when `distance` is);

- `cycle_time` (seconds), `vehicles` and `cycle_assumed`: see the
  section on them; `vehicles` is `NA` without a headway.

A network without public transport, or a date without service, gives a
table without rows. Tables are tibbles by default;
`options(peabiru.output = "data.frame")` gives base `data.frame`s and
`options(peabiru.output = "data.table")` gives `data.table`s (see
[peabiru-package](peabiru-package.md)).

## Details

The trips counted are those whose service runs on `date` (see
[`check_transit_availability()`](check_transit_availability.md)). A trip
belongs to the band in which it leaves its first stop, and to none when
that time is in no band. A trip of `frequencies.txt` counts as its
departures: one at the start of each of its periods and every headway
after it, before the period's end (the table `frequencies` of
[`transit_patterns()`](transit_patterns.md)), each with the running time
of the trip.

## Cycle time and vehicles

`cycle_time` and `vehicles` are a planning formula, not a schedule. With
`by = c("route_id", "direction_id")`, for a route with trips of both
directions in the band, the cycle is the median running time of
direction 0, plus that of direction 1, plus two layovers, and both rows
have it. Where the other direction is not there (a route with one
direction in the band, trips without `direction_id`, or rows that are
patterns), it is twice the row's median running time plus two layovers,
and `cycle_assumed` is `TRUE`: the way back is assumed to take as long.
`vehicles` is `cycle_time / headway_mean` rounded up, with the row's own
headway. With `by = "route_id"` the trips of the two directions are in
one row, their headways cannot be told apart, and the three columns are
`NA`. For the vehicles the timetable itself needs, trip by trip, see
[`transit_vehicles()`](transit_vehicles.md).

## Routes without `direction_id`

Where the trips of a route have no 'GTFS' `direction_id`, the default
`by` cannot tell its two directions apart: the route has one row per
band, with `direction_id` `NA`, that holds the trips of both directions.
Its `headway_mean` and `headway_max` are then about half those of each
direction, and `vehicles` about twice (the cycle assumes a way back,
which the row already counts). A message of class
`peabiru_supply_direction` says once per call how many routes of the
result are so
([`suppressMessages()`](https://rdrr.io/r/base/message.html) silences
it); the table is the same with or without it. For those routes use
`by = "pattern"`, whose rows are of one direction, and
[`transit_vehicles()`](transit_vehicles.md) for the vehicles.

## Quantiles

The median and the percentiles of running times are taken from the
sorted values without interpolation, the mean of the two neighbours
where the quantile falls exactly between two values: what
`quantile(x, p, type = 2)` gives. They are whole or half seconds.

## See also

Other network functions: [`build_network()`](build_network.md),
[`check_transit_availability()`](check_transit_availability.md),
[`find_snap()`](find_snap.md),
[`get_gtfs_errors()`](get_gtfs_errors.md),
[`save_network()`](save_network.md),
[`street_network_bbox()`](street_network_bbox.md),
[`street_network_to_sf()`](street_network_to_sf.md),
[`transit_network_to_sf()`](transit_network_to_sf.md),
[`transit_patterns()`](transit_patterns.md),
[`transit_vehicles()`](transit_vehicles.md)

## Examples

``` r
data_path <- system.file("extdata/spo", package = "peabiru")
network <- build_network(data_path, n_threads = 2)
supply <- transit_supply(network, "2019-05-13")
head(supply[, c("route_id", "direction_id", "trips", "headway_mean", "vehicles")])
#> # A tibble: 6 × 5
#>   route_id direction_id trips headway_mean vehicles
#>   <chr>           <int> <int>        <dbl>    <int>
#> 1 2002-10             0   164         519.       14
#> 2 2105-10             0    68         994.       15
#> 3 2105-10             1    67        1009.       15
#> 4 2161-10             0    74         962.       13
#> 5 2161-10             1    74        1159.       11
#> 6 4491-10             0    57        1254.        7

# by time band
bands <- list(c("05:00", "09:00"), c("09:00", "16:00"), c("16:00", "20:00"))
peak <- transit_supply(network, "2019-05-13", time_bands = bands, layover = 300)
head(peak[, c("route_id", "direction_id", "band", "trips", "headway_mean")])
#> # A tibble: 6 × 5
#>   route_id direction_id  band trips headway_mean
#>   <chr>           <int> <int> <int>        <dbl>
#> 1 2002-10             0     1    42         342.
#> 2 2002-10             0     2    63         401.
#> 3 2002-10             0     3    38         383.
#> 4 2105-10             0     1    19         733.
#> 5 2105-10             0     2    26         972 
#> 6 2105-10             0     3    15         943.
```
