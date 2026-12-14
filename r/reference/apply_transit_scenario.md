# Apply a public transport scenario to a network

`apply_transit_scenario()` gives a new network: `network` changed by the
modifications, one after the other. The new network is used like any
other, by every function of the package
([`travel_time_matrix()`](travel_time_matrix.md),
[`accessibility()`](accessibility.md),
[`detailed_itineraries()`](detailed_itineraries.md),
[`trip_options()`](trip_options.md),
[`transit_supply()`](transit_supply.md),
[`save_network()`](save_network.md), ...), and `network` stays as it
was, so results before and after are two calls with two networks.
`transit_scenario_summary()` says what each modification did.

## Usage

``` r
apply_transit_scenario(network, modifications)

transit_scenario_summary(network)
```

## Arguments

- network:

  A network built by [`build_network()`](build_network.md) (or derived
  from one by this function).

- modifications:

  A modification ([`scale_frequency()`](scale_frequency.md),
  [`remove_trips()`](scale_frequency.md),
  [`adjust_speed()`](scale_frequency.md), [`add_stops()`](add_route.md),
  [`add_route()`](add_route.md), [`reroute()`](add_route.md)) or a list
  of them, applied in order: each one sees the network the ones before
  it left.

## Value

`apply_transit_scenario()`: a network (see
[`build_network()`](build_network.md)). With an empty list, `network`
itself.

`transit_scenario_summary()`: a table with one row per modification, in
the order they were applied (along every scenario that led to the
network; no rows for a network as built):

- `modification`: its position, from 1;

- `type`: `"scale_frequency"`, `"remove_trips"`, `"adjust_speed"`,
  `"add_stops"`, `"add_route"` or `"reroute"`;

- `route_id`: the routes, separated by `|` (empty for `add_stops`);

- `factor`: `NA` for the types that take none;

- `patterns`: patterns with selected trips; for `add_route`, the pattern
  added (1);

- `stops_added`: stops added to the network (`add_stops`);

- `trips_before` and `trips_after`: scheduled trips selected, and the
  trips in their place afterwards (for `reroute`, the same trips, on
  their new way);

- `departures_before` and `departures_after`: departures of the selected
  parts of the periods of trips of `frequencies.txt` (one at the start
  of each period and every headway after it, before its end), and of the
  periods in their place afterwards (for `add_route`, none before and
  the departures of the new route after).

The counts are over every service of the feeds, not those of one date:
for a date, compare [`transit_supply()`](transit_supply.md) of the two
networks. Tables are tibbles by default;
`options(peabiru.output = "data.frame")` gives base `data.frame`s and
`options(peabiru.output = "data.table")` gives `data.table`s (see
[peabiru-package](peabiru-package.md)).

## Details

What the two networks hold in common in memory depends on the scenario.
With changes to the timetable alone
([`scale_frequency()`](scale_frequency.md),
[`remove_trips()`](scale_frequency.md),
[`adjust_speed()`](scale_frequency.md)) it is the streets, the stops and
the walking times between them, and only the timetables of the patterns
that change are copied: a scenario takes a fraction of a second and
little memory, whatever the size of the network. With new routes or
trips sent another way ([`add_route()`](add_route.md),
[`reroute()`](add_route.md)) the transfers between stops are found again
for the new network. With new stops ([`add_stops()`](add_route.md)) the
new network has its own copy of the streets, with the new stops linked
to them, and of the walking times from the stops. A scenario can be
applied to a scenario.

Patterns keep their numbers, stops and lines, and new stops and patterns
come after the ones the network has, so the tables of
[`transit_patterns()`](transit_patterns.md) and
[`transit_supply()`](transit_supply.md) of the two networks can be
compared row by row. The results are those of a network built from
'GTFS' feeds with the same changes written into them, except for what a
build takes from the order of the trips (the pattern numbers, the order
of the routes, and the line of a pattern, drawn along the shape of its
first trip).

The modifications change public transport only: `fare_structure` and the
street scenarios (`new_carspeeds`, `new_lts`) of the routing functions
work on the new network as on any other.

## See also

Other transit scenario functions: [`add_route()`](add_route.md),
[`scale_frequency()`](scale_frequency.md)

## Examples

``` r
data_path <- system.file("extdata/spo", package = "peabiru")
network <- build_network(data_path, n_threads = 2)

scenario <- apply_transit_scenario(network, list(
  scale_frequency("CPTM L07", 2, start = "06:00", end = "10:00"),
  adjust_speed("CPTM L10", 1.2),
  remove_trips("CPTM L11", direction_id = 1)
))
transit_scenario_summary(scenario)
#> # A tibble: 3 × 10
#>   modification type            route_id factor patterns stops_added trips_before
#>          <int> <chr>           <chr>     <dbl>    <int>       <int>        <int>
#> 1            1 scale_frequency CPTM L07    2          2           0            0
#> 2            2 adjust_speed    CPTM L10    1.2        2           0            0
#> 3            3 remove_trips    CPTM L11   NA          1           0            0
#> # ℹ 3 more variables: trips_after <int>, departures_before <dbl>,
#> #   departures_after <dbl>

# before and after, by route
before <- transit_supply(network, "2019-05-13")
after <- transit_supply(scenario, "2019-05-13")
routes <- c("CPTM L07", "CPTM L10", "CPTM L11")
before[before$route_id %in% routes, c("route_id", "direction_id", "trips", "headway_mean")]
#> # A tibble: 6 × 4
#>   route_id direction_id trips headway_mean
#>   <chr>           <int> <int>        <dbl>
#> 1 CPTM L07            0   161         446.
#> 2 CPTM L07            1   161         446.
#> 3 CPTM L10            0   182         394.
#> 4 CPTM L10            1   182         394.
#> 5 CPTM L11            0   223         323.
#> 6 CPTM L11            1   223         323.
after[after$route_id %in% routes, c("route_id", "direction_id", "trips", "headway_mean")]
#> # A tibble: 5 × 4
#>   route_id direction_id trips headway_mean
#>   <chr>           <int> <int>        <dbl>
#> 1 CPTM L07            0   198         362.
#> 2 CPTM L07            1   198         362.
#> 3 CPTM L10            0   182         394.
#> 4 CPTM L10            1   182         394.
#> 5 CPTM L11            0   223         323.
```
