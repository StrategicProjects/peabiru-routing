# Fares and Pareto frontiers

peabiru computes the fare of each public transport trip from a *fare
structure*, which describes how much each ride costs and which transfers
are discounted; the routing functions take it as `fare_structure`. With
one, public transport is routed with the multi-criteria router
(McRAPTOR), which keeps at each stop the trips that are faster or
cheaper than the others, over `time_window * draws_per_minute` departure
times sampled in the window.

## The fare structure

[`setup_fare_structure()`](../reference/setup_fare_structure.md) builds
one where every route, fare type and transfer costs the same; edit it to
follow the fare rules of the city.

\
`fares`` ``<-`` `[`setup_fare_structure`](../reference/setup_fare_structure.md)`(``network``, base_fare ``=`` ``4.4``, by ``=`` ``"MODE"``)`\
`fares``$``fares_per_type`\
`#> ``# A tibble: 3 × 5`\
`#>   type   unlimited_transfers allow_same_route_transfer use_route_fare  fare`\
`#>   ``<chr>``  ``<lgl>``               ``<lgl>``                     ``<lgl>``          ``<dbl>`\
`#> ``1`` SUBWAY FALSE               FALSE                     FALSE            4.4`\
`#> ``2`` BUS    FALSE               FALSE                     FALSE            4.4`\
`#> ``3`` RAIL   FALSE               FALSE                     FALSE            4.4`\
[`head`](https://rdrr.io/r/utils/head.html)`(``fares``$``fares_per_transfer``, ``3``)`\
`#> ``# A tibble: 3 × 3`\
`#>   first_leg second_leg  fare`\
`#>   ``<chr>``     ``<chr>``      ``<dbl>`\
`#> ``1`` BUS       SUBWAY       4.4`\
`#> ``2`` SUBWAY    SUBWAY       4.4`\
`#> ``3`` BUS       BUS          4.4`

The rules: the first ride costs its route’s fare (the type’s `fare`, or
the route’s own `route_fare` when the type has `use_route_fare`); a ride
of the same type as the one before is free when the type has
`unlimited_transfers`; otherwise, while fewer than
`max_discounted_transfers` discounts were used, a ride boarded within
`transfer_time_allowance` minutes of the previous boarding, with a row
of `fares_per_transfer` for the two types (and not on the same route,
unless the type has `allow_same_route_transfer`), brings the two rides
to that row’s `fare`; any other ride costs its full fare. The total is
capped at `fare_cap`.

\
`fares``$``fares_per_transfer``$``fare`` ``<-`` ``6.6``   ``# two rides together`\
`fares``$``transfer_time_allowance`` ``<-`` ``60L``   ``# within an hour`

[`write_fare_structure()`](../reference/write_fare_structure.md) and
[`read_fare_structure()`](../reference/read_fare_structure.md) write and
read a structure as a `.zip` file of five CSV files (the settings and
the three tables), to keep it or share it.

\
`path`` ``<-`` `[`tempfile`](https://rdrr.io/r/base/tempfile.html)`(``fileext ``=`` ``".zip"``)`\
[`write_fare_structure`](../reference/write_fare_structure.md)`(``fares``, ``path``)`\
[`identical`](https://rdrr.io/r/base/identical.html)`(`[`read_fare_structure`](../reference/read_fare_structure.md)`(``path``)``, ``fares``)`\
`#> [1] TRUE`

## Routing with fares

`max_fare` keeps, for each pair, the fastest trip that costs no more
than it, in
[`travel_time_matrix()`](../reference/travel_time_matrix.md),
[`accessibility()`](../reference/accessibility.md) and
[`detailed_itineraries()`](../reference/detailed_itineraries.md):

\
`ttm`` ``<-`` `[`travel_time_matrix`](../reference/travel_time_matrix.md)`(`\
`  ``network``, ``points``, ``points``,`\
`  mode ``=`` `[`c`](https://rdrr.io/r/base/c.html)`(``"WALK"``, ``"TRANSIT"``)``, departure_datetime ``=`` ``departure``,`\
`  fare_structure ``=`` ``fares``, max_fare ``=`` ``4.4``,`\
`  draws_per_minute ``=`` ``1``, seed ``=`` ``42`\
`)`\
[`head`](https://rdrr.io/r/utils/head.html)`(``ttm``)`\
`#> ``# A tibble: 6 × 3`\
`#>   from_id         to_id           travel_time_p50`\
`#>   ``<chr>``           ``<chr>``                     ``<int>`\
`#> ``1`` 89a8100c00fffff 89a8100c00fffff               0`\
`#> ``2`` 89a8100c00fffff 89a8100c007ffff               7`\
`#> ``3`` 89a8100c00fffff 89a8100c077ffff              10`\
`#> ``4`` 89a8100c00fffff 89a8100c03bffff               8`\
`#> ``5`` 89a8100c00fffff 89a8100c033ffff              13`\
`#> ``6`` 89a8100c00fffff 89a8100c0afffff              23`

### Frequency-based trips

This sample’s GTFS gives every trip by frequency (`frequencies.txt`), in
several periods of the day. When fares are counted in the travel times
([`travel_time_matrix()`](../reference/travel_time_matrix.md),
[`accessibility()`](../reference/accessibility.md) and
[`pareto_frontier()`](../reference/pareto_frontier.md) with a fare
structure), a frequency-based trip is boarded at its first vehicle after
the traveller is ready at the stop, in whichever of its periods that
vehicle runs, with the vehicles of each period placed at random in every
draw as without fares. When no fare limit binds, the travel times are
those without fares, up to the sampling of the departure times (with
fares, `time_window * draws_per_minute` departures are drawn at random
in the window):

\
`no_limit`` ``<-`` `[`travel_time_matrix`](../reference/travel_time_matrix.md)`(`\
`  ``network``, ``points``, ``points``,`\
`  mode ``=`` `[`c`](https://rdrr.io/r/base/c.html)`(``"WALK"``, ``"TRANSIT"``)``, departure_datetime ``=`` ``departure``,`\
`  fare_structure ``=`` ``fares``, seed ``=`` ``42`\
`)`\
`no_fares`` ``<-`` `[`travel_time_matrix`](../reference/travel_time_matrix.md)`(`\
`  ``network``, ``points``, ``points``,`\
`  mode ``=`` `[`c`](https://rdrr.io/r/base/c.html)`(``"WALK"``, ``"TRANSIT"``)``, departure_datetime ``=`` ``departure``, seed ``=`` ``42`\
`)`\
`both`` ``<-`` `[`merge`](https://rdrr.io/r/base/merge.html)`(``no_limit``, ``no_fares``, by ``=`` `[`c`](https://rdrr.io/r/base/c.html)`(``"from_id"``, ``"to_id"``)``)`\
[`summary`](https://rdrr.io/r/base/summary.html)`(``both``$``travel_time_p50.x`` ``-`` ``both``$``travel_time_p50.y``)`\
`#>      Min.   1st Qu.    Median      Mean   3rd Qu.      Max. `\
`#> -1.000000  0.000000  0.000000  0.001372  0.000000  2.000000`

[`pareto_frontier()`](../reference/pareto_frontier.md) gives, for each
pair, the travel time at each fare cutoff where it changes.
`monetary_cost` is the cutoff as the router reads it, a 32-bit float.

\
`pf`` ``<-`` `[`pareto_frontier`](../reference/pareto_frontier.md)`(`\
`  ``network``, ``points``[``1``:``3``, ``]``, ``points``,`\
`  mode ``=`` `[`c`](https://rdrr.io/r/base/c.html)`(``"WALK"``, ``"TRANSIT"``)``, departure_datetime ``=`` ``departure``,`\
`  fare_structure ``=`` ``fares``, fare_cutoffs ``=`` `[`c`](https://rdrr.io/r/base/c.html)`(``0``, ``4.4``, ``6.6``)``, seed ``=`` ``42`\
`)`\
[`head`](https://rdrr.io/r/utils/head.html)`(``pf``)`\
`#> ``# A tibble: 6 × 5`\
`#>   from_id         to_id           percentile travel_time monetary_cost`\
`#>   ``<chr>``           ``<chr>``                ``<int>``       ``<int>``         ``<dbl>`\
`#> ``1`` 89a8100c00fffff 89a8100c00fffff         50           0             0`\
`#> ``2`` 89a8100c00fffff 89a8100c007ffff         50           7             0`\
`#> ``3`` 89a8100c00fffff 89a8100c077ffff         50          10             0`\
`#> ``4`` 89a8100c00fffff 89a8100c03bffff         50           8             0`\
`#> ``5`` 89a8100c00fffff 89a8100c033ffff         50          13             0`\
`#> ``6`` 89a8100c00fffff 89a8100c0afffff         50          23             0`

The frontier has a row at fare 0 for the pairs reached on foot, and
further rows where paying for one ride, or two, makes the trip faster.

## Alternative itineraries

`detailed_itineraries(shortest_path = FALSE)` lists the alternatives
McRAPTOR finds, one per sequence of routes, up to `suboptimal_minutes`
slower than the best; with a fare structure, each with its fare
(`total_fare`) and the fare paid by the end of each leg
(`cumulative_fare`). On a network whose GTFS has frequency-based trips,
as this sample’s, the itineraries are routed with expected waits and the
alternatives are the trip by the street mode alone and the trips of each
departure minute that no other beats on both time and fare (see
[Detailed itineraries](itineraries.html#frequency-based-trips)):

\
`trips`` ``<-`` `[`detailed_itineraries`](../reference/detailed_itineraries.md)`(`\
`  ``network``, ``points``[``1``, ``]``, ``points``[``20``, ``]``, mode ``=`` `[`c`](https://rdrr.io/r/base/c.html)`(``"WALK"``, ``"TRANSIT"``)``,`\
`  departure_datetime ``=`` ``departure``, fare_structure ``=`` ``fares``,`\
`  shortest_path ``=`` ``FALSE``, drop_geometry ``=`` ``TRUE`\
`)`\
[`as.data.frame`](https://rdrr.io/r/base/as.data.frame.html)`(``trips``[``, `[`c`](https://rdrr.io/r/base/c.html)`(``"option"``, ``"total_duration"``, ``"total_fare"``, ``"mode"``,`\
`                        ``"route"``, ``"wait"``, ``"cumulative_fare"``)``]``)`\
`#>   option total_duration total_fare   mode    route wait cumulative_fare`\
`#> 1      1           29.2        0.0   WALK           0.0             0.0`\
`#> 2      2           28.1        4.4   WALK           0.0             0.0`\
`#> 3      2           28.1        4.4 SUBWAY METRÔ L3  2.5             4.4`\
`#> 4      2           28.1        4.4   WALK           0.0             4.4`\
`#> 5      3           27.7        6.6   WALK           0.0             0.0`\
`#> 6      3           27.7        6.6 SUBWAY METRÔ L1  2.0             4.4`\
`#> 7      3           27.7        6.6   WALK           0.0             4.4`\
`#> 8      3           27.7        6.6 SUBWAY METRÔ L3  2.5             6.6`\
`#> 9      3           27.7        6.6   WALK           0.0             6.6`

The walk costs nothing; one metro line saves a minute for the fare of a
ride, and the two lines together a little more for the fare of the
transfer.

## Trip options

To see every trip worth considering between two points, faster or
cheaper, with fewer transfers or less walking, and not only the fastest
one, see [`trip_options()`](../reference/trip_options.md), peabiru’s own
multi-criteria planner: [Trip options](trip-options.md).
