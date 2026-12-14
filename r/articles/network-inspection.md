# Inspecting a network

Before routing, it helps to look at the network: whether the points
reach the streets, which streets each mode may use, where the stops are,
on which dates services run and what is wrong with the feeds. This page
uses the São Paulo sample that ships with the package.

\
[`library`](https://rdrr.io/r/base/library.html)`(`[`peabiru`](https://strategicprojects.github.io/peabiru-routing/r/)`)`\
`data_path`` ``<-`` `[`system.file`](https://rdrr.io/r/base/system.file.html)`(``"extdata/spo"``, package ``=`` ``"peabiru"``)`\
`network`` ``<-`` `[`build_network`](../reference/build_network.md)`(``data_path``, n_threads ``=`` ``2``)`\
`network`\
`#> <peabiru_network>`\
`#>   data path: /Users/leite/Github/peabiru-routing/.claude/scratch/sessao-1112/ns/rlib-0110/peabiru/extdata/spo`\
`#>   streets:   2,609 vertices, 5,518 edges`\
`#>   transit:   1 feed(s) (spo_gtfs), 654 stops, 36 patterns, 6 services, frequency-based trips`\
`#>   elevation: NONE`

## Where points snap

Routing starts and ends at the nearest point of a street the mode may
use, looked for within 300 m and then within `radius`.
[`find_snap()`](../reference/find_snap.md) shows where that is, and how
far:

\
`points`` ``<-`` `[`read.csv`](https://rdrr.io/r/utils/read.table.html)`(`[`file.path`](https://rdrr.io/r/base/file.path.html)`(``data_path``, ``"spo_points.csv"``)``)`\
`snap`` ``<-`` `[`find_snap`](../reference/find_snap.md)`(``network``, ``points``, mode ``=`` ``"CAR"``)`\
[`head`](https://rdrr.io/r/utils/head.html)`(``snap``)`\
`#> ``# A tibble: 6 × 7`\
`#>   point_id          lat   lon snap_lat snap_lon distance found`\
`#>   ``<chr>``           ``<dbl>`` ``<dbl>``    ``<dbl>``    ``<dbl>``    ``<dbl>`` ``<lgl>`\
`#> ``1`` 89a8100c00fffff -``23.6`` -``46.6``    -``23.6``    -``46.6``   78.4   TRUE `\
`#> ``2`` 89a8100c007ffff -``23.6`` -``46.6``    -``23.6``    -``46.6``   53.7   TRUE `\
`#> ``3`` 89a8100c077ffff -``23.6`` -``46.6``    -``23.6``    -``46.6``    0.768 TRUE `\
`#> ``4`` 89a8100c03bffff -``23.6`` -``46.6``    -``23.6``    -``46.6``    1.38  TRUE `\
`#> ``5`` 89a8100c033ffff -``23.6`` -``46.6``    -``23.6``    -``46.6``   42.6   TRUE `\
`#> ``6`` 89a8100c0afffff -``23.6`` -``46.6``    -``23.6``    -``46.6``  132.    TRUE`\
[`summary`](https://rdrr.io/r/base/summary.html)`(``snap``$``distance``)`\
`#>     Min.  1st Qu.   Median     Mean  3rd Qu.     Max. `\
`#>   0.7684  42.8258  77.2961  90.9706 136.3365 241.4890`

A point that does not snap (`found = FALSE`) is not routed and has no
rows in the results.

## The street network

[`street_network_bbox()`](../reference/street_network_bbox.md) gives the
extent of the street network, and
[`street_network_to_sf()`](../reference/street_network_to_sf.md) its
vertices and edges as `sf`, with the modes each edge allows, the car
speed and the level of traffic stress for cyclists:

\
[`street_network_bbox`](../reference/street_network_bbox.md)`(``network``, output ``=`` ``"vector"``)`\
`#>      xmin      ymin      xmax      ymax `\
`#> -46.64771 -23.56534 -46.61130 -23.53711`\
`streets`` ``<-`` `[`street_network_to_sf`](../reference/street_network_to_sf.md)`(``network``)`\
[`head`](https://rdrr.io/r/utils/head.html)`(``streets``$``edges``[``, `[`c`](https://rdrr.io/r/base/c.html)`(``"edge_index"``, ``"osm_id"``, ``"street_class"``, ``"length"``,`\
`                       ``"walk"``, ``"car"``, ``"car_speed"``, ``"bicycle"``, ``"bicycle_lts"``)``]``)`\
`#> Simple feature collection with 6 features and 9 fields`\
`#> Geometry type: LINESTRING`\
`#> Dimension:     XY`\
`#> Bounding box:  xmin: -46.63534 ymin: -23.55117 xmax: -46.63387 ymax: -23.542`\
`#> Geodetic CRS:  WGS 84`\
`#> ``# A tibble: 6 × 10`\
`#>   edge_index  osm_id street_class length walk  car   car_speed bicycle`\
`#>        ``<int>``   ``<dbl>`` ``<chr>``         ``<dbl>`` ``<lgl>`` ``<lgl>``     ``<dbl>`` ``<lgl>``  `\
`#> ``1``          0 4``331``470 OTHER         179.  FALSE TRUE       50.0 TRUE   `\
`#> ``2``          1 4``331``470 OTHER         179.  FALSE FALSE      50.0 FALSE  `\
`#> ``3``          2 8``103``459 OTHER          73.6 TRUE  TRUE       20.0 TRUE   `\
`#> ``4``          3 8``103``459 OTHER          73.6 TRUE  TRUE       20.0 TRUE   `\
`#> ``5``          4 8``103``459 OTHER          27.0 TRUE  TRUE       20.0 TRUE   `\
`#> ``6``          5 8``103``459 OTHER          27.0 TRUE  TRUE       20.0 TRUE   `\
`#> ``# ℹ 2 more variables: bicycle_lts <int>, geometry <LINESTRING [°]>`\
[`table`](https://rdrr.io/r/base/table.html)`(``streets``$``edges``$``bicycle_lts``)`\
`#> `\
`#>    1    2    3    4 `\
`#> 2120  313  519 2270`

\
[`plot`](https://rdrr.io/r/graphics/plot.default.html)`(``streets``$``edges``[``"bicycle_lts"``]``, main ``=`` ``NULL``, key.pos ``=`` ``1``)`

![The streets of the sample, coloured by the level of traffic stress for
cyclists, from 1 to
4.](network-inspection_files/figure-html/lts-map-1.png)

## The transit network

[`transit_network_to_sf()`](../reference/transit_network_to_sf.md) gives
the stops (with whether each is linked to the street network) and one
line per trip pattern of each route:

\
`transit`` ``<-`` `[`transit_network_to_sf`](../reference/transit_network_to_sf.md)`(``network``)`\
[`head`](https://rdrr.io/r/utils/head.html)`(``transit``$``stops``)`\
`#> Simple feature collection with 6 features and 4 fields`\
`#> Geometry type: POINT`\
`#> Dimension:     XY`\
`#> Bounding box:  xmin: -46.61977 ymin: -23.54202 xmax: -46.6146 ymax: -23.53415`\
`#> Geodetic CRS:  WGS 84`\
`#> ``# A tibble: 6 × 5`\
`#>   stop_index stop_id        stop_name linked_to_street              geometry`\
`#>        ``<int>`` ``<chr>``          ``<chr>``     ``<lgl>``                      ``<POINT [°]>`\
`#> ``1``          0 spo_gtfs:1000… R. Silva… TRUE             (-46.61467 -23.53415)`\
`#> ``2``          1 spo_gtfs:1000… R. Silva… TRUE             (-46.61595 -23.53545)`\
`#> ``3``          2 spo_gtfs:1000… R. João … TRUE             (-46.61977 -23.53527)`\
`#> ``4``          3 spo_gtfs:1000… Lgo. Da … TRUE             (-46.61736 -23.54202)`\
`#> ``5``          4 spo_gtfs:1000… R. Orien… TRUE              (-46.6146 -23.53777)`\
`#> ``6``          5 spo_gtfs:1000… R. Orien… TRUE              (-46.61672 -23.5379)`\
[`head`](https://rdrr.io/r/utils/head.html)`(``sf``::`[`st_drop_geometry`](https://r-spatial.github.io/sf/reference/st_geometry.html)`(``transit``$``routes``)``)`\
`#> ``# A tibble: 6 × 6`\
`#>   agency_id agency_name route_id long_name                      short_name mode `\
`#>   ``<chr>``     ``<chr>``       ``<chr>``    ``<chr>``                          ``<chr>``      ``<chr>`\
`#> ``1`` 1         SPTRANS     2002-10  Term. Pq. D. Pedro Ii - Term.… 2002-10    BUS  `\
`#> ``2`` 1         SPTRANS     2105-10  Jd. Filhos Da Terra - Lgo. Da… 2105-10    BUS  `\
`#> ``3`` 1         SPTRANS     2105-10  Jd. Filhos Da Terra - Lgo. Da… 2105-10    BUS  `\
`#> ``4`` 1         SPTRANS     2161-10  Pq. Edu Chaves - Pça. Do Corr… 2161-10    BUS  `\
`#> ``5`` 1         SPTRANS     2161-10  Pq. Edu Chaves - Pça. Do Corr… 2161-10    BUS  `\
`#> ``6`` 1         SPTRANS     4491-10  Zoológico - Term. Pq. D. Pedr… 4491-10    BUS`

## Trip patterns and timetables

[`transit_patterns()`](../reference/transit_patterns.md) gives the
timetable the network routes on as tables: the trip patterns (the trips
of a route that call at the same stops in the same order), the stops of
each pattern, the trips and, with `stop_times = TRUE`, the time of every
trip at every stop. Patterns are numbered from 0, as the network holds
them; the stops of a pattern from 1:

\
`tables`` ``<-`` `[`transit_patterns`](../reference/transit_patterns.md)`(``network``, stop_times ``=`` ``TRUE``)`\
[`vapply`](https://rdrr.io/r/base/lapply.html)`(``tables``, ``nrow``, `[`integer`](https://rdrr.io/r/base/integer.html)`(``1``)``)`\
`#>      patterns pattern_stops         trips   frequencies    stop_times `\
`#>            36           860            36           704           860`\
[`head`](https://rdrr.io/r/utils/head.html)`(``tables``$``patterns``, ``3``)`\
`#> ``# A tibble: 3 × 7`\
`#>   pattern route_id direction_id mode  n_stops n_trips shape_id`\
`#>     ``<int>`` ``<chr>``           ``<int>`` ``<chr>``   ``<int>``   ``<int>`` ``<chr>``   `\
`#> ``1``       0 2002-10             0 BUS        22       1 ``NA``      `\
`#> ``2``       1 2105-10             0 BUS        60       1 ``NA``      `\
`#> ``3``       2 2105-10             1 BUS        52       1 ``NA`\
[`head`](https://rdrr.io/r/utils/head.html)`(``tables``$``pattern_stops``, ``3``)`\
`#> ``# A tibble: 3 × 6`\
`#>   pattern stop_sequence stop_id            pickup dropoff shape_dist`\
`#>     ``<int>``         ``<int>`` ``<chr>``              ``<lgl>``  ``<lgl>``        ``<dbl>`\
`#> ``1``       0             1 spo_gtfs:800016549 TRUE   TRUE            0 `\
`#> ``2``       0             2 spo_gtfs:800016589 TRUE   TRUE          356.`\
`#> ``3``       0             3 spo_gtfs:800016590 TRUE   TRUE          660.`

With `ride_details = TRUE`, the rides of
[`detailed_itineraries()`](../reference/detailed_itineraries.md) and of
[`trip_options()`](../reference/trip_options.md) name their pattern,
their trip and the positions of the stops where they board and alight.
Joined to these tables, a ride gives the stops it passes and the time at
each (seconds counted from the start of the vehicle on the
frequency-based routes of the sample, from midnight on scheduled ones):

\
`trips`` ``<-`` `[`trip_options`](../reference/trip_options.md)`(``network``, ``points``[``11``, ``]``, ``points``[``13``, ``]``,`\
`                      departure_datetime ``=`` `[`as.POSIXct`](https://rdrr.io/r/base/as.POSIXlt.html)`(``"2019-05-13 14:00:00"``,`\
`                                                      tz ``=`` ``"America/Sao_Paulo"``)``,`\
`                      drop_geometry ``=`` ``TRUE``, ride_details ``=`` ``TRUE``, n_threads ``=`` ``2``)`\
`legs`` ``<-`` ``trips``$``itineraries`\
`ride`` ``<-`` ``legs``[``!`[`is.na`](https://rdrr.io/r/base/NA.html)`(``legs``$``pattern``)``, ``]``[``1``, ``]`\
`ride``[`[`c`](https://rdrr.io/r/base/c.html)`(``"mode"``, ``"route"``, ``"trip_id"``, ``"pattern"``, ``"board_stop_sequence"``, ``"alight_stop_sequence"``)``]`\
`#> ``# A tibble: 1 × 6`\
`#>   mode  route   trip_id   pattern board_stop_sequence alight_stop_sequence`\
`#>   ``<chr>`` ``<chr>``   ``<chr>``       ``<int>``               ``<int>``                ``<int>`\
`#> ``1`` BUS   2002-10 2002-10-0       0                  18                   21`\
`stops`` ``<-`` `[`merge`](https://rdrr.io/r/base/merge.html)`(``ride``, ``tables``$``pattern_stops``, by ``=`` ``"pattern"``)`\
`stops`` ``<-`` ``stops``[``stops``$``stop_sequence`` ``>=`` ``stops``$``board_stop_sequence`` ``&`\
`                 ``stops``$``stop_sequence`` ``<=`` ``stops``$``alight_stop_sequence``, ``]`\
`stops`` ``<-`` `[`merge`](https://rdrr.io/r/base/merge.html)`(``stops``, ``tables``$``stop_times``, by ``=`` `[`c`](https://rdrr.io/r/base/c.html)`(``"pattern"``, ``"trip_id"``, ``"stop_sequence"``)``)`\
`stops``[`[`c`](https://rdrr.io/r/base/c.html)`(``"stop_sequence"``, ``"stop_id"``, ``"arrival"``, ``"departure"``, ``"shape_dist"``)``]`\
`#>   stop_sequence            stop_id arrival departure shape_dist`\
`#> 1            18   spo_gtfs:6714596    2210      2210   3951.092`\
`#> 2            19   spo_gtfs:8010197    2340      2340   4600.827`\
`#> 3            20   spo_gtfs:8010157    2470      2470   4619.459`\
`#> 4            21 spo_gtfs:800016949    2600      2600   4964.354`

The fifth table, `frequencies`, has the periods of the trips of
`frequencies.txt`: a vehicle leaves the first stop at `start` and every
`headway` seconds after it, before `end`.

\
[`head`](https://rdrr.io/r/utils/head.html)`(``tables``$``frequencies``, ``3``)`\
`#> ``# A tibble: 3 × 6`\
`#>   trip_id   pattern start   end headway exact_times`\
`#>   ``<chr>``       ``<int>`` ``<int>`` ``<int>``   ``<int>`` ``<lgl>``      `\
`#> ``1`` 2002-10-0       0     0  ``3``540    ``3``600 FALSE      `\
`#> ``2`` 2002-10-0       0 ``14``400 ``17``940     900 FALSE      `\
`#> ``3`` 2002-10-0       0 ``18``000 ``21``540     360 FALSE`

## Supply by route and time band

[`transit_supply()`](../reference/transit_supply.md) reads from that
timetable what the network offers on a date: for each route and
direction and each time band, the trips, the headways, the running
times, the length and speed of the line, the vehicle-hours and the
vehicle-kilometres. A trip belongs to the band in which it leaves its
first stop, and a frequency trip counts as its departures. Without
`time_bands` the whole day is one band:

\
`bands`` ``<-`` `[`list`](https://rdrr.io/r/base/list.html)`(`[`c`](https://rdrr.io/r/base/c.html)`(``"05:00"``, ``"09:00"``)``, `[`c`](https://rdrr.io/r/base/c.html)`(``"09:00"``, ``"16:00"``)``, `[`c`](https://rdrr.io/r/base/c.html)`(``"16:00"``, ``"20:00"``)``)`\
`supply`` ``<-`` `[`transit_supply`](../reference/transit_supply.md)`(``network``, ``"2019-05-13"``, time_bands ``=`` ``bands``)`\
`supply``[``1``:``3``, `[`c`](https://rdrr.io/r/base/c.html)`(``"route_id"``, ``"direction_id"``, ``"band"``, ``"trips"``, ``"headway_mean"``,`\
`              ``"running_time_median"``, ``"vehicle_hours"``, ``"cycle_time"``, ``"vehicles"``)``]`\
`#> ``# A tibble: 3 × 9`\
`#>   route_id direction_id  band trips headway_mean running_time_median`\
`#>   ``<chr>``           ``<int>`` ``<int>`` ``<int>``        ``<dbl>``               ``<dbl>`\
`#> ``1`` 2002-10             0     1    42         342.                ``2``880`\
`#> ``2`` 2002-10             0     2    63         401.                ``2``880`\
`#> ``3`` 2002-10             0     3    38         383.                ``2``880`\
`#> ``# ℹ 3 more variables: vehicle_hours <dbl>, cycle_time <dbl>, vehicles <int>`

`by = "route_id"` gives one row per route and band, and `by = "pattern"`
one per trip pattern. The median and the percentiles of the running
times are those of `quantile(type = 2)`: no interpolation, the mean of
the two neighbours where the quantile falls between two values.
`distance` and the columns that come from it are missing where the line
of a pattern cannot be measured, as in most of this sample, whose lines
leave the streets of the crop.

`cycle_time` and `vehicles` are a planning formula, not a schedule: the
cycle is the median running time of the two directions of the route in
the band plus two layovers (`layover`, 600 seconds unless told), and the
vehicles are the cycle over the mean headway, rounded up. Where a route
has trips of one direction only, the way back is taken to last as long,
and `cycle_assumed` says so.

A feed may leave `direction_id` out. The trips of such a route cannot be
told apart by direction, so the route has one row per band, with
`direction_id` `NA`, that holds both directions: its headways are about
half those of each direction and its `vehicles` about twice. A message
of class `peabiru_supply_direction` says once per call how many routes
of the result are so. For them, `by = "pattern"` gives rows of one
direction, and [`transit_vehicles()`](../reference/transit_vehicles.md)
the vehicles.

## Vehicles of the timetable

[`transit_vehicles()`](../reference/transit_vehicles.md) counts the
vehicles the timetable itself needs, trip by trip. A block of the feed
(`block_id`) is one vehicle; the other trips of a route are chained, a
vehicle that ends a trip at a stop taking a later trip of the route that
leaves from the same stop. For that way of chaining the count is exact:
no assignment of the trips to vehicles that only leave from where they
arrived uses fewer. Vehicles are not moved empty between terminals nor
lent between routes, so a schedule with deadheading or interlining can
need fewer:

\
`fleet`` ``<-`` `[`transit_vehicles`](../reference/transit_vehicles.md)`(``network``, ``"2019-05-13"``)`\
[`names`](https://rdrr.io/r/base/names.html)`(``fleet``)`\
`#> [1] "blocks"     "in_service" "summary"`\
[`tail`](https://rdrr.io/r/utils/head.html)`(``fleet``$``summary``, ``3``)`\
`#> ``# A tibble: 3 × 7`\
`#>   route_id trips vehicles peak_vehicles peak_time vehicle_hours layover_hours`\
`#>   ``<chr>``    ``<int>``    ``<int>``         ``<int>``     ``<int>``         ``<dbl>``         ``<dbl>`\
`#> ``1`` METRÔ L4   748       22            22     ``69``600          262.          36.9`\
`#> ``2`` METRÔ L5   350       16            16     ``27``300          280           79.1`\
`#> ``3`` ``NA``        ``7``948      884           535     ``28``200         ``7``581.        ``2``174.`\
[`head`](https://rdrr.io/r/utils/head.html)`(``fleet``$``blocks``[`[`c`](https://rdrr.io/r/base/c.html)`(``"vehicle"``, ``"route_id"``, ``"trip_id"``, ``"departure"``, ``"arrival"``, ``"order"``)``]``, ``3``)`\
`#> ``# A tibble: 3 × 6`\
`#>   vehicle route_id trip_id   departure arrival order`\
`#>     ``<int>`` ``<chr>``    ``<chr>``         ``<int>``   ``<int>`` ``<int>`\
`#> ``1``       1 2002-10  2002-10-0         0    ``2``880     1`\
`#> ``2``       2 2002-10  2002-10-0     ``14``400   ``17``280     1`\
`#> ``3``       3 2002-10  2002-10-0     ``15``300   ``18``180     1`

`summary` has one row per route and a last one for all of them;
`in_service` has the vehicles on a trip every `resolution` seconds, for
a chart of the day. Terminals of a route that are a few metres apart
(the two sides of a street) are one place with `terminal_radius`, and
`layover` is the time a vehicle needs between two trips.

The count depends much on that distance: with 0 (the default) a vehicle
only leaves from the very stop it arrived at, which is an upper bound
and can be far above what runs when the two directions of a route end at
different stops of a terminal; `peak_vehicles`, the most vehicles on a
trip at one time, is the lower bound. Try a few values around the
distance between the terminals of the network.

For instance:

\
`near`` ``<-`` `[`transit_vehicles`](../reference/transit_vehicles.md)`(``network``, ``"2019-05-13"``, layover ``=`` ``120``, terminal_radius ``=`` ``300``)`\
[`tail`](https://rdrr.io/r/utils/head.html)`(``near``$``summary``, ``1``)`\
`#> ``# A tibble: 1 × 7`\
`#>   route_id trips vehicles peak_vehicles peak_time vehicle_hours layover_hours`\
`#>   ``<chr>``    ``<int>``    ``<int>``         ``<int>``     ``<int>``         ``<dbl>``         ``<dbl>`\
`#> ``1`` ``NA``        ``7``948      637           535     ``28``200         ``7``581.         ``2``648.`

## Dates with service

Public transport is only routed on dates when services run.
[`check_transit_availability()`](../reference/check_transit_availability.md)
counts the services active on each date: without dates, every date with
service; with `dates`, or `start_date` and `end_date`, those dates.

\
[`check_transit_availability`](../reference/check_transit_availability.md)`(``network``, start_date ``=`` ``"2019-05-11"``,`\
`                           end_date ``=`` ``"2019-05-14"``)`\
`#> ``# A tibble: 4 × 4`\
`#>   date       total_services active_services pct_active`\
`#>   ``<date>``              ``<int>``           ``<int>``      ``<dbl>`\
`#> ``1`` 2019-05-11              6               4      0.667`\
`#> ``2`` 2019-05-12              6               3      0.5  `\
`#> ``3`` 2019-05-13              6               3      0.5  `\
`#> ``4`` 2019-05-14              6               3      0.5`

## GTFS errors

[`get_gtfs_errors()`](../reference/get_gtfs_errors.md) lists the errors
found in the feeds, as the validator gtfs-lib reports them. This feed
has a few of priority `"MEDIUM"` (duplicated keys), which do not stop a
network from being built:

\
[`get_gtfs_errors`](../reference/get_gtfs_errors.md)`(``network``)`\
`#> ``# A tibble: 7 × 6`\
`#>   file      line type              field      id    priority`\
`#>   ``<chr>``    ``<int>`` ``<chr>``             ``<chr>``      ``<chr>`` ``<chr>``   `\
`#> ``1`` agency       3 DuplicateKeyError agency_id  1     MEDIUM  `\
`#> ``2`` calendar     8 DuplicateKeyError service_id USD   MEDIUM  `\
`#> ``3`` calendar     9 DuplicateKeyError service_id U__   MEDIUM  `\
`#> ``4`` calendar    10 DuplicateKeyError service_id US_   MEDIUM  `\
`#> ``5`` calendar    11 DuplicateKeyError service_id _SD   MEDIUM  `\
`#> ``6`` calendar    12 DuplicateKeyError service_id __D   MEDIUM  `\
`#> ``7`` calendar    13 DuplicateKeyError service_id _S_   MEDIUM`

Errors of priority `"HIGH"` do: a feed whose trips refer to a route that
does not exist, for instance. Here is a copy of the sample feed with one
such trip.

\
`broken`` ``<-`` `[`file.path`](https://rdrr.io/r/base/file.path.html)`(`[`tempdir`](https://rdrr.io/r/base/tempfile.html)`(``)``, ``"spo_broken"``)`\
`gtfs`` ``<-`` `[`file.path`](https://rdrr.io/r/base/file.path.html)`(`[`tempdir`](https://rdrr.io/r/base/tempfile.html)`(``)``, ``"spo_gtfs"``)`\
[`dir.create`](https://rdrr.io/r/base/files2.html)`(``broken``, showWarnings ``=`` ``FALSE``)`\
[`dir.create`](https://rdrr.io/r/base/files2.html)`(``gtfs``, showWarnings ``=`` ``FALSE``)`\
[`invisible`](https://rdrr.io/r/base/invisible.html)`(`[`file.copy`](https://rdrr.io/r/base/files.html)`(`[`file.path`](https://rdrr.io/r/base/file.path.html)`(``data_path``, ``"spo_osm.pbf"``)``, ``broken``)``)`\
[`unzip`](https://rdrr.io/r/utils/unzip.html)`(`[`file.path`](https://rdrr.io/r/base/file.path.html)`(``data_path``, ``"spo_gtfs.zip"``)``, exdir ``=`` ``gtfs``)`\
`trips`` ``<-`` `[`read.csv`](https://rdrr.io/r/utils/read.table.html)`(`[`file.path`](https://rdrr.io/r/base/file.path.html)`(``gtfs``, ``"trips.txt"``)``, colClasses ``=`` ``"character"``)`\
`trips``$``route_id``[``1``]`` ``<-`` ``"NO_SUCH_ROUTE"`\
[`write.csv`](https://rdrr.io/r/utils/write.table.html)`(``trips``, `[`file.path`](https://rdrr.io/r/base/file.path.html)`(``gtfs``, ``"trips.txt"``)``, row.names ``=`` ``FALSE``, quote ``=`` ``FALSE``)`\
`old`` ``<-`` `[`setwd`](https://rdrr.io/r/base/getwd.html)`(``gtfs``)`\
`utils``::`[`zip`](https://rdrr.io/r/utils/zip.html)`(`[`file.path`](https://rdrr.io/r/base/file.path.html)`(``broken``, ``"spo_gtfs.zip"``)``, `[`list.files`](https://rdrr.io/r/base/list.files.html)`(``)``, flags ``=`` ``"-q"``)`\
[`setwd`](https://rdrr.io/r/base/getwd.html)`(``old``)`

[`build_network()`](../reference/build_network.md) refuses it, and
[`get_gtfs_errors()`](../reference/get_gtfs_errors.md) takes the
directory (there is no network to pass) and lists the errors:

\
[`build_network`](../reference/build_network.md)`(``broken``, n_threads ``=`` ``2``)`\
`#> ``Error```  in `rs_build_network()`: ``\
`#> ``!`` High priority GTFS errors found; network build failed (spo_gtfs.zip: 1 error). Use get_gtfs_errors("/private/var/folders/j9/7g_srh2x0d71c5q0pbj5mxh40000gn/T/RtmpTqN5EM/spo_broken") to see them.`\
`errors`` ``<-`` `[`get_gtfs_errors`](../reference/get_gtfs_errors.md)`(``broken``)`\
`errors``[``errors``$``priority`` ``==`` ``"HIGH"``, ``]`\
`#> ``# A tibble: 1 × 6`\
`#>   file   line type                      field    id    priority`\
`#>   ``<chr>`` ``<int>`` ``<chr>``                     ``<chr>``    ``<chr>`` ``<chr>``   `\
`#> ``1`` trips     2 ReferentialIntegrityError route_id ``""``    HIGH`

Nothing is written to the data directory: the errors are found again
from the feeds each time.
