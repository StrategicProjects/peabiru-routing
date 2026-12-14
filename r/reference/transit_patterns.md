# Trip patterns and timetables of the transit network

The public transport of a network as tables: its trip patterns, the
stops of each, its trips, the periods of its frequency trips and, if
asked, the times of every trip at every stop. A *trip pattern* is the
trips of one route that call at the same stops in the same order with
the same boarding and alighting rules; it is what the routing functions
ride, and what a ride of an itinerary names with `ride_details = TRUE`
(see [`detailed_itineraries()`](detailed_itineraries.md)). The tables
are the timetable the network routes on, so they answer questions about
the supply (headways, cycle times, which routes serve a stop) without
reading the 'GTFS' a second time, and they give the stops a ride passes
between boarding and alighting.

## Usage

``` r
transit_patterns(network, stop_times = FALSE)
```

## Arguments

- network:

  A network built with [`build_network()`](build_network.md).

- stop_times:

  A logical. Whether to add the table `stop_times`, one row per trip and
  stop (large: on a metropolitan network, millions of rows). Defaults to
  `FALSE`.

## Value

A list of tables:

- `patterns`, one row per trip pattern: `pattern` (its number, from 0:
  the patterns are numbered as the network holds them, like `stop_index`
  in [`transit_network_to_sf()`](transit_network_to_sf.md)), `route_id`
  (as in the feed), `direction_id` (the 'GTFS' `direction_id` of its
  trips, 0 or 1; `NA` when they have none or do not agree), `mode` (as
  the rides of itineraries name it: `"BUS"`, `"RAIL"`, `"SUBWAY"`, ...),
  `n_stops`, `n_trips` and `shape_id` (the 'GTFS' shape its rides are
  drawn along, `NA` without one);

- `pattern_stops`, one row per stop of each pattern, in order:
  `pattern`, `stop_sequence` (the position of the stop in the pattern,
  from 1; it is not the `stop_sequence` of the feed, whose numbers can
  differ between the trips of a pattern), `stop_id`
  (`"<feed>:<stop_id>"`, as in
  [`transit_network_to_sf()`](transit_network_to_sf.md) and in the
  `board_stop_id` of itineraries), `pickup` and `dropoff` (whether
  vehicles can be boarded and left there) and `shape_dist` (metres from
  the first stop of the pattern along the line itineraries draw for its
  rides, so that the difference between two stops is the `distance` of a
  ride between them, before rounding; `NA` for the stops of a pattern
  whose line cannot be drawn, such as one without a shape with a stop
  that is not linked to the streets);

- `trips`, one row per trip, by pattern and first departure: `trip_id`
  (as in the feed; with feeds that share trip ids, a trip is named by
  `pattern` and `trip_id` together), `pattern`, `service_id`,
  `direction_id`, `first_departure` and `last_arrival` (seconds after
  midnight of the service day, above 86400 past midnight) and
  `frequency` (`TRUE` for a trip of `frequencies.txt`, whose times are a
  template counted from the start of each vehicle);

- `frequencies`, one row per period of each frequency trip (the rows of
  `frequencies.txt` the network routes on), in the order of `trips` and
  then by start; without rows when the feeds have none: `trip_id`,
  `pattern`, `start` and `end` (seconds after midnight: a vehicle leaves
  the first stop at `start` and every `headway` after it, before `end`),
  `headway` (seconds) and `exact_times` (`TRUE` when the feed fixes
  those times, 'GTFS' `exact_times = 1`; `FALSE` when it only gives the
  headway);

- `stop_times` (with `stop_times = TRUE`), one row per trip and stop:
  `trip_id`, `pattern`, `stop_sequence` (as in `pattern_stops`),
  `arrival` and `departure` (seconds, as in `trips`).

A network without public transport gives tables without rows. Tables are
tibbles by default; `options(peabiru.output = "data.frame")` gives base
`data.frame`s and `options(peabiru.output = "data.table")` gives
`data.table`s (see [peabiru-package](peabiru-package.md)).

## Details

Trips left out when the network was built (without stop times, or with
times that go backwards, for instance) and on-demand trips are not in
the tables, and a stop time without a time has the one the routing
functions use (interpolated between the timed stops).

## Joining itineraries to the tables

With `ride_details = TRUE`, each ride of
[`detailed_itineraries()`](detailed_itineraries.md) and of
[`trip_options()`](trip_options.md) has `pattern`, `trip_id`,
`board_stop_sequence` and `alight_stop_sequence`. The stops of the ride
are the rows of `pattern_stops` of that pattern from one sequence to the
other, and their times those of `stop_times` for the same `pattern` and
`trip_id`:

    tables <- transit_patterns(network, stop_times = TRUE)
    rides <- legs[!is.na(legs$pattern), ]
    stops <- merge(rides, tables$pattern_stops, by = "pattern")
    stops <- stops[stops$stop_sequence >= stops$board_stop_sequence &
                   stops$stop_sequence <= stops$alight_stop_sequence, ]
    stops <- merge(stops, tables$stop_times,
                   by = c("pattern", "trip_id", "stop_sequence"))

## See also

Other network functions: [`build_network()`](build_network.md),
[`check_transit_availability()`](check_transit_availability.md),
[`find_snap()`](find_snap.md),
[`get_gtfs_errors()`](get_gtfs_errors.md),
[`save_network()`](save_network.md),
[`street_network_bbox()`](street_network_bbox.md),
[`street_network_to_sf()`](street_network_to_sf.md),
[`transit_network_to_sf()`](transit_network_to_sf.md),
[`transit_supply()`](transit_supply.md),
[`transit_vehicles()`](transit_vehicles.md)

## Examples

``` r
data_path <- system.file("extdata/spo", package = "peabiru")
network <- build_network(data_path, n_threads = 2)
tables <- transit_patterns(network)
head(tables$patterns)
#> # A tibble: 6 × 7
#>   pattern route_id direction_id mode  n_stops n_trips shape_id
#>     <int> <chr>           <int> <chr>   <int>   <int> <chr>   
#> 1       0 2002-10             0 BUS        22       1 NA      
#> 2       1 2105-10             0 BUS        60       1 NA      
#> 3       2 2105-10             1 BUS        52       1 NA      
#> 4       3 2161-10             0 BUS        54       1 NA      
#> 5       4 2161-10             1 BUS        59       1 NA      
#> 6       5 4491-10             0 BUS        43       1 NA      
head(tables$pattern_stops)
#> # A tibble: 6 × 6
#>   pattern stop_sequence stop_id            pickup dropoff shape_dist
#>     <int>         <int> <chr>              <lgl>  <lgl>        <dbl>
#> 1       0             1 spo_gtfs:800016549 TRUE   TRUE            0 
#> 2       0             2 spo_gtfs:800016589 TRUE   TRUE          356.
#> 3       0             3 spo_gtfs:800016590 TRUE   TRUE          660.
#> 4       0             4 spo_gtfs:800016591 TRUE   TRUE         1003.
#> 5       0             5 spo_gtfs:800012730 TRUE   TRUE         1326.
#> 6       0             6 spo_gtfs:670012731 TRUE   TRUE         1556.
# trips per route
table(tables$patterns$route_id[tables$trips$pattern + 1])
#> 
#>  2002-10  2105-10  2161-10  4491-10  5290-10  6450-51 CPTM L07 CPTM L08 
#>        1        2        2        2        2        1        2        2 
#> CPTM L09 CPTM L10 CPTM L11 CPTM L12 CPTM L13 METRÔ 15 METRÔ L1 METRÔ L2 
#>        2        2        2        2        2        2        2        2 
#> METRÔ L3 METRÔ L4 METRÔ L5 
#>        2        2        2 
```
