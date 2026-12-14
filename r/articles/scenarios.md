# Scenarios: car speeds and traffic stress

Every routing function takes three arguments that change the street
network for that call only: `new_carspeeds` (car speeds by
‘OpenStreetMap’ way, or by area), `carspeed_scale` (a factor for every
other street) and `new_lts` (levels of traffic stress for cyclists, by
way or by line). The network itself does not change. This page uses the
Porto Alegre sample of r5r 2.5.0 and the scenario tables that come with
it.

\
[`library`](https://rdrr.io/r/base/library.html)`(`[`peabiru`](https://strategicprojects.github.io/peabiru-routing/r/)`)`\
`poa`` ``<-`` ``poa_sample``(`[`c`](https://rdrr.io/r/base/c.html)`(``"poa_osm.pbf"``, ``"poa_hexgrid.csv"``, ``"poa_osm_congestion.csv"``,`\
`                    ``"poa_poly_congestion.rds"``, ``"poa_osm_lts.csv"``, ``"poa_ls_lts.rds"``)``)`\
`poa_network`` ``<-`` `[`build_network`](../reference/build_network.md)`(``poa``, n_threads ``=`` ``2``)`\
`hexes`` ``<-`` `[`read.csv`](https://rdrr.io/r/utils/read.table.html)`(`[`file.path`](https://rdrr.io/r/base/file.path.html)`(``poa``, ``"poa_hexgrid.csv"``)``)`\
`pts`` ``<-`` ``hexes``[`[`seq`](https://rdrr.io/r/base/seq.html)`(``1``, `[`nrow`](https://rdrr.io/r/base/nrow.html)`(``hexes``)``, by ``=`` ``25``)``, ``]`\
\
`car`` ``<-`` ``function``(``...``)`` ``{`\
`  `[`travel_time_matrix`](../reference/travel_time_matrix.md)`(``poa_network``, ``pts``, ``pts``, mode ``=`` ``"CAR"``, n_threads ``=`` ``2``, ``...``)`\
`}`\
`base`` ``<-`` ``car``(``)`\
[`mean`](https://rdrr.io/r/base/mean.html)`(``base``$``travel_time_p50``)`\
`#> [1] 14.1696`

## Car speeds by way

A data frame with `osm_id`, `max_speed` and `speed_type` gives, for each
way, a factor of its car speed (`"scale"`) or a new speed (`"km/h"`); a
speed of 0 closes the way to cars.

\
`congestion`` ``<-`` `[`read.csv`](https://rdrr.io/r/utils/read.table.html)`(`[`file.path`](https://rdrr.io/r/base/file.path.html)`(``poa``, ``"poa_osm_congestion.csv"``)``)`\
[`head`](https://rdrr.io/r/utils/head.html)`(``congestion``)`\
`#>      osm_id max_speed speed_type`\
`#> 1  27184648       0.5      scale`\
`#> 2 762361901       0.5      scale`\
`#> 3 568609955       0.5      scale`\
`#> 4 709834913       0.5      scale`\
`#> 5 709834914       0.5      scale`\
`#> 6  77705540       0.5      scale`\
`slow`` ``<-`` ``car``(``new_carspeeds ``=`` ``congestion``)`\
[`mean`](https://rdrr.io/r/base/mean.html)`(``slow``$``travel_time_p50``)`\
`#> [1] 14.178`

`carspeed_scale` multiplies the car speed of every street the table
leaves out (all of them without a table):

\
`rush_hour`` ``<-`` ``car``(``carspeed_scale ``=`` ``0.7``)`\
[`mean`](https://rdrr.io/r/base/mean.html)`(``rush_hour``$``travel_time_p50``)`\
`#> [1] 18.416`

Car speeds are kept as 16-bit centimetres per second, so a factor or a
speed that would bring a speed to 0 or less, or beyond that range, is an
error rather than a wrapped-around speed.

## Car speeds by area

An `sf` data frame of polygons with `poly_id`, `scale` and `priority`
gives each street the factor of the polygon it meets with the highest
priority (ties: the one it overlaps most).

\
`areas`` ``<-`` `[`readRDS`](https://rdrr.io/r/base/readRDS.html)`(`[`file.path`](https://rdrr.io/r/base/file.path.html)`(``poa``, ``"poa_poly_congestion.rds"``)``)`\
`areas`\
`#> Simple feature collection with 2 features and 3 fields`\
`#> Geometry type: POLYGON`\
`#> Dimension:     XY`\
`#> Bounding box:  xmin: -51.24537 ymin: -30.04352 xmax: -51.21426 ymax: -30.02548`\
`#> Geodetic CRS:  WGS 84`\
`#>   poly_id scale priority                       geometry`\
`#> 1       1   0.7        1 POLYGON ((-51.22463 -30.034...`\
`#> 2       2   0.8        2 POLYGON ((-51.21426 -30.034...`\
`by_area`` ``<-`` ``car``(``new_carspeeds ``=`` ``areas``)`\
[`mean`](https://rdrr.io/r/base/mean.html)`(``by_area``$``travel_time_p50``)`\
`#> [1] 14.2188`

## Traffic stress

`new_lts` changes the level of traffic stress (1 to 4) cyclists meet, by
way (`osm_id`, `lts`) or along lines (an `sf` of `LINESTRING`s with
`line_id`, `lts` and `priority`, each street taking the level of the
nearest line). A cyclist rides only on streets up to `max_lts` and walks
the bicycle elsewhere:

\
`lts`` ``<-`` `[`read.csv`](https://rdrr.io/r/utils/read.table.html)`(`[`file.path`](https://rdrr.io/r/base/file.path.html)`(``poa``, ``"poa_osm_lts.csv"``)``)`\
[`head`](https://rdrr.io/r/utils/head.html)`(``lts``)`\
`#>      osm_id lts`\
`#> 1  27184648   1`\
`#> 2 762361901   1`\
`#> 3 568609955   1`\
`#> 4 709834913   1`\
`#> 5 709834914   1`\
`#> 6  77705540   1`\
`bike`` ``<-`` ``function``(``...``)`` ``{`\
`  `[`travel_time_matrix`](../reference/travel_time_matrix.md)`(``poa_network``, ``pts``, ``pts``, mode ``=`` ``"BICYCLE"``, max_lts ``=`` ``2``,`\
`                     n_threads ``=`` ``2``, ``...``)`\
`}`\
[`c`](https://rdrr.io/r/base/c.html)`(``base ``=`` `[`mean`](https://rdrr.io/r/base/mean.html)`(``bike``(``)``$``travel_time_p50``)``,`\
`  scenario ``=`` `[`mean`](https://rdrr.io/r/base/mean.html)`(``bike``(``new_lts ``=`` ``lts``)``$``travel_time_p50``)``)`\
`#>     base scenario `\
`#> 52.25908 52.21227`

A scenario changes the street search from the origins (the trip without
public transport, and access to it by bicycle or car) but not the egress
from the stops, and, on a network with an elevation raster, the call
runs without slope costs, with a warning (see
[Elevation](elevation.md)).

## Public transport: a network with another timetable

The scenarios above change the streets for one call. A change to public
transport is made another way:
[`apply_transit_scenario()`](../reference/apply_transit_scenario.md)
takes a network and gives a new one, with more or fewer departures on
some routes ([`scale_frequency()`](../reference/scale_frequency.md)),
trips taken out ([`remove_trips()`](../reference/scale_frequency.md)) or
faster or slower running
([`adjust_speed()`](../reference/scale_frequency.md)). The new network
is used like any other, and the one it came from stays as it was, so
before and after are the same call on two networks. The two share the
streets and the stops in memory, and making one takes a fraction of a
second. This section uses the sample that comes with the package, a part
of the centre of Sao Paulo:

\
`spo`` ``<-`` `[`system.file`](https://rdrr.io/r/base/system.file.html)`(``"extdata/spo"``, package ``=`` ``"peabiru"``)`\
`network`` ``<-`` `[`build_network`](../reference/build_network.md)`(``spo``, n_threads ``=`` ``2``)`\
\
`scenario`` ``<-`` `[`apply_transit_scenario`](../reference/apply_transit_scenario.md)`(``network``, `[`list`](https://rdrr.io/r/base/list.html)`(`\
`  ``# twice the departures of line 7 in the morning`\
`  `[`scale_frequency`](../reference/scale_frequency.md)`(``"CPTM L07"``, ``2``, start ``=`` ``"06:00"``, end ``=`` ``"10:00"``)``,`\
`  ``# line 10 runs 20% faster`\
`  `[`adjust_speed`](../reference/scale_frequency.md)`(``"CPTM L10"``, ``1.2``)``,`\
`  ``# one direction of line 11 is taken out`\
`  `[`remove_trips`](../reference/scale_frequency.md)`(``"CPTM L11"``, direction_id ``=`` ``1``)`\
`)``)`\
[`transit_scenario_summary`](../reference/apply_transit_scenario.md)`(``scenario``)`\
`#> ``# A tibble: 3 × 10`\
`#>   modification type            route_id factor patterns stops_added trips_before`\
`#>          ``<int>`` ``<chr>``           ``<chr>``     ``<dbl>``    ``<int>``       ``<int>``        ``<int>`\
`#> ``1``            1 scale_frequency CPTM L07    2          2           0            0`\
`#> ``2``            2 adjust_speed    CPTM L10    1.2        2           0            0`\
`#> ``3``            3 remove_trips    CPTM L11   ``NA``          1           0            0`\
`#> ``# ℹ 3 more variables: trips_after <int>, departures_before <dbl>,`\
`#> ``#   departures_after <dbl>`

Each modification acts on the trips of its routes, which `direction_id`,
`pattern`, `trip_id` and the time of day from `start` to `end` narrow
down; [`?scale_frequency`](../reference/scale_frequency.md) has the
exact rule of each. The summary counts what each one changed: `trips_*`
are scheduled trips, `departures_*` those of trips of `frequencies.txt`,
which is how this feed describes its service.
[`transit_supply()`](../reference/transit_supply.md) of the two networks
shows the change by route:

\
`routes`` ``<-`` `[`c`](https://rdrr.io/r/base/c.html)`(``"CPTM L07"``, ``"CPTM L10"``, ``"CPTM L11"``)`\
`show`` ``<-`` `[`c`](https://rdrr.io/r/base/c.html)`(``"route_id"``, ``"direction_id"``, ``"trips"``, ``"headway_mean"``, ``"running_time_median"``)`\
`before`` ``<-`` `[`transit_supply`](../reference/transit_supply.md)`(``network``, ``"2019-05-13"``)`\
`after`` ``<-`` `[`transit_supply`](../reference/transit_supply.md)`(``scenario``, ``"2019-05-13"``)`\
`before``[``before``$``route_id`` `[`%in%`](https://rdrr.io/r/base/match.html)` ``routes``, ``show``]`\
`#> ``# A tibble: 6 × 5`\
`#>   route_id direction_id trips headway_mean running_time_median`\
`#>   ``<chr>``           ``<int>`` ``<int>``        ``<dbl>``               ``<dbl>`\
`#> ``1`` CPTM L07            0   161         446.                ``8``160`\
`#> ``2`` CPTM L07            1   161         446.                ``8``160`\
`#> ``3`` CPTM L10            0   182         394.                ``5``040`\
`#> ``4`` CPTM L10            1   182         394.                ``5``040`\
`#> ``5`` CPTM L11            0   223         323.                ``5``040`\
`#> ``6`` CPTM L11            1   223         323.                ``5``040`\
`after``[``after``$``route_id`` `[`%in%`](https://rdrr.io/r/base/match.html)` ``routes``, ``show``]`\
`#> ``# A tibble: 5 × 5`\
`#>   route_id direction_id trips headway_mean running_time_median`\
`#>   ``<chr>``           ``<int>`` ``<int>``        ``<dbl>``               ``<dbl>`\
`#> ``1`` CPTM L07            0   198         362.                ``8``160`\
`#> ``2`` CPTM L07            1   198         362.                ``8``160`\
`#> ``3`` CPTM L10            0   182         394.                ``4``200`\
`#> ``4`` CPTM L10            1   182         394.                ``4``200`\
`#> ``5`` CPTM L11            0   223         323.                ``5``040`

And the routing functions give the effect on travel times. Here every
route runs 30% faster:

\
`pts`` ``<-`` `[`read.csv`](https://rdrr.io/r/utils/read.table.html)`(`[`file.path`](https://rdrr.io/r/base/file.path.html)`(``spo``, ``"spo_points.csv"``)``)`\
`all_routes`` ``<-`` `[`unique`](https://rdrr.io/r/base/unique.html)`(`[`transit_patterns`](../reference/transit_patterns.md)`(``network``)``$``patterns``$``route_id``)`\
`faster`` ``<-`` `[`apply_transit_scenario`](../reference/apply_transit_scenario.md)`(``network``, `[`adjust_speed`](../reference/scale_frequency.md)`(``all_routes``, ``1.3``)``)`\
`by_transit`` ``<-`` ``function``(``net``)`` ``{`\
`  `[`travel_time_matrix`](../reference/travel_time_matrix.md)`(``net``, ``pts``, ``pts``, mode ``=`` `[`c`](https://rdrr.io/r/base/c.html)`(``"WALK"``, ``"TRANSIT"``)``,`\
`                     departure_datetime ``=`` `[`as.POSIXct`](https://rdrr.io/r/base/as.POSIXlt.html)`(``"2019-05-13 14:00:00"``,`\
`                                                     tz ``=`` ``"America/Sao_Paulo"``)``,`\
`                     time_window ``=`` ``30``, seed ``=`` ``1``, n_threads ``=`` ``2``)`\
`}`\
[`c`](https://rdrr.io/r/base/c.html)`(``before ``=`` `[`mean`](https://rdrr.io/r/base/mean.html)`(``by_transit``(``network``)``$``travel_time_p50``)``,`\
`  after ``=`` `[`mean`](https://rdrr.io/r/base/mean.html)`(``by_transit``(``faster``)``$``travel_time_p50``)``)`\
`#>   before    after `\
`#> 18.02606 17.64746`

A scenario can be applied to a scenario, and
[`save_network()`](../reference/save_network.md) keeps one in a file,
with its summary. A modification that selects no trip is an error that
says which one and why, instead of a scenario that silently changes
nothing.

## Public transport: new stops, new routes and other ways

Three more modifications change the lines themselves.
[`add_stops()`](../reference/add_route.md) adds stops,
[`add_route()`](../reference/add_route.md) a route that runs every so
many minutes along a list of stops, and
[`reroute()`](../reference/add_route.md) sends trips of a route another
way between two of their stops. They go in the same list as the others,
in order: a stop is added before the route that calls at it.

\
`stops`` ``<-`` `[`transit_patterns`](../reference/transit_patterns.md)`(``network``)``$``pattern_stops`\
`stops`` ``<-`` ``stops``$``stop_id``[``stops``$``pattern`` ``==`` ``0``]``   ``# the stops of bus route 2002-10`\
\
`lines`` ``<-`` `[`apply_transit_scenario`](../reference/apply_transit_scenario.md)`(``network``, `[`list`](https://rdrr.io/r/base/list.html)`(`\
`  ``# a stop on a street the route does not pass`\
`  `[`add_stops`](../reference/add_route.md)`(`[`data.frame`](https://rdrr.io/r/base/data.frame.html)`(``stop_id ``=`` ``"new:1"``, lat ``=`` ``-``23.54365``, lon ``=`` ``-``46.63264``,`\
`                       stop_name ``=`` ``"New stop"``)``)``,`\
`  ``# a route from the terminal to the end of 2002-10 by the new stop:`\
`  ``# every 10 minutes in the morning, every 20 until 20:00, at 20 km/h`\
`  `[`add_route`](../reference/add_route.md)`(``"N1"``, `[`c`](https://rdrr.io/r/base/c.html)`(``stops``[``1``]``, ``"new:1"``, ``stops``[``22``]``)``,`\
`            headways ``=`` `[`data.frame`](https://rdrr.io/r/base/data.frame.html)`(``start ``=`` `[`c`](https://rdrr.io/r/base/c.html)`(``"06:00"``, ``"09:00"``)``,`\
`                                  end ``=`` `[`c`](https://rdrr.io/r/base/c.html)`(``"09:00"``, ``"20:00"``)``,`\
`                                  headway ``=`` `[`c`](https://rdrr.io/r/base/c.html)`(``600``, ``1200``)``)``,`\
`            speed ``=`` ``20``, route_short_name ``=`` ``"N1"``)``,`\
`  ``# from 12:00 to 18:00 route 2002-10 goes from its third stop to its`\
`  ``# sixth by the new stop, in 90 and 120 seconds, standing 15 s there`\
`  `[`reroute`](../reference/add_route.md)`(``"2002-10"``, ``stops``[``3``]``, ``stops``[``6``]``, via ``=`` ``"new:1"``, times ``=`` `[`c`](https://rdrr.io/r/base/c.html)`(``90``, ``120``)``,`\
`          dwell ``=`` ``15``, start ``=`` ``"12:00"``, end ``=`` ``"18:00"``)`\
`)``)`\
[`transit_scenario_summary`](../reference/apply_transit_scenario.md)`(``lines``)`\
`#> ``# A tibble: 3 × 10`\
`#>   modification type      route_id  factor patterns stops_added trips_before`\
`#>          ``<int>`` ``<chr>``     ``<chr>``      ``<dbl>``    ``<int>``       ``<int>``        ``<int>`\
`#> ``1``            1 add_stops ``""``            ``NA``        0           1            0`\
`#> ``2``            2 add_route ``"``N1``"``          ``NA``        1           0            0`\
`#> ``3``            3 reroute   ``"``2002-10``"``     ``NA``        1           0            0`\
`#> ``# ℹ 3 more variables: trips_after <int>, departures_before <dbl>,`\
`#> ``#   departures_after <dbl>`

New stops are linked to the streets as the stops of a feed are when the
network is built, and the transfers around them are found the same way,
so the network of the scenario has its own copy of the streets: it takes
longer to make than the scenarios of the section before, and holds more
memory. The new route and the new way come after the patterns the
network had, which keep their numbers:

\
`tables`` ``<-`` `[`transit_patterns`](../reference/transit_patterns.md)`(``lines``, stop_times ``=`` ``TRUE``)`\
[`tail`](https://rdrr.io/r/utils/head.html)`(``tables``$``patterns``, ``2``)`\
`#> ``# A tibble: 2 × 7`\
`#>   pattern route_id direction_id mode  n_stops n_trips shape_id `\
`#>     ``<int>`` ``<chr>``           ``<int>`` ``<chr>``   ``<int>``   ``<int>`` ``<chr>``    `\
`#> ``1``      36 N1                 ``NA`` BUS         3       1 N1:shape1`\
`#> ``2``      37 2002-10             0 BUS        21       1 ``NA`\
`# the new route: its stops, the distance along the streets, the times`\
[`merge`](https://rdrr.io/r/base/merge.html)`(``tables``$``pattern_stops``[``tables``$``pattern_stops``$``pattern`` ``==`` ``36``, ``]``,`\
`      ``tables``$``stop_times``[``tables``$``stop_times``$``trip_id`` ``==`` ``"N1:1"``, ``]``)`\
`#>   pattern stop_sequence            stop_id pickup dropoff shape_dist trip_id`\
`#> 1      36             1 spo_gtfs:800016549   TRUE    TRUE      0.000    N1:1`\
`#> 2      36             2              new:1   TRUE    TRUE   1112.262    N1:1`\
`#> 3      36             3 spo_gtfs:800015053   TRUE    TRUE   1609.874    N1:1`\
`#>   arrival departure`\
`#> 1       0         0`\
`#> 2     200       200`\
`#> 3     290       290`

With `speed`, the time of each stretch is that of the shortest way
between the two stops along the streets cars may use; `times` gives the
seconds of each stretch instead. A new route runs every day unless
`service_id` names a service of the network. The trips
[`reroute()`](../reference/add_route.md) selects move to a new pattern,
and the others stay on the old way: here the trip of `frequencies.txt`
is split in two, `2002-10-0` with the periods outside 12:00 to 18:00 and
`2002-10-0:r1` with those inside.
[`?add_route`](../reference/add_route.md) has the exact rules.

A point by the new stop is now four minutes nearer to the terminal:

\
`od`` ``<-`` `[`data.frame`](https://rdrr.io/r/base/data.frame.html)`(``id ``=`` `[`c`](https://rdrr.io/r/base/c.html)`(``"terminal"``, ``"new stop"``)``, lat ``=`` `[`c`](https://rdrr.io/r/base/c.html)`(``-``23.5472``, ``-``23.5437``)``,`\
`                 lon ``=`` `[`c`](https://rdrr.io/r/base/c.html)`(``-``46.6296``, ``-``46.6326``)``)`\
`to_new_stop`` ``<-`` ``function``(``net``)`` ``{`\
`  `[`travel_time_matrix`](../reference/travel_time_matrix.md)`(``net``, ``od``[``1``, ``]``, ``od``[``2``, ``]``, mode ``=`` `[`c`](https://rdrr.io/r/base/c.html)`(``"WALK"``, ``"TRANSIT"``)``,`\
`                     departure_datetime ``=`` `[`as.POSIXct`](https://rdrr.io/r/base/as.POSIXlt.html)`(``"2019-05-13 14:00:00"``,`\
`                                                     tz ``=`` ``"America/Sao_Paulo"``)``,`\
`                     time_window ``=`` ``30``, seed ``=`` ``1``, max_walk_time ``=`` ``10``)`\
`}`\
[`rbind`](https://rdrr.io/r/base/cbind.html)`(``before ``=`` ``to_new_stop``(``network``)``, after ``=`` ``to_new_stop``(``lines``)``)`\
`#> ``# A tibble: 2 × 3`\
`#>   from_id  to_id    travel_time_p50`\
`#> ``*`` ``<chr>``    ``<chr>``              ``<int>`\
`#> ``1`` terminal new stop              14`\
`#> ``2`` terminal new stop              10`
