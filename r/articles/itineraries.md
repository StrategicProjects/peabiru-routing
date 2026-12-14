# Detailed itineraries

[`travel_time_matrix()`](../reference/travel_time_matrix.md) says how
long a trip takes;
[`detailed_itineraries()`](../reference/detailed_itineraries.md) says
how it is made: each leg on foot, by bicycle, by car or on a ride, with
its duration, waiting time, distance, route and line.

This page uses the Porto Alegre sample of r5r 2.5.0 (about 2 MB,
downloaded once), whose bus and train feeds have timetables: every ride
of its itineraries is a vehicle that runs, boarded at its scheduled
time. On routes given by frequencies, such as those of the São Paulo
sample that ships with the package, there is no such departure, and the
itineraries have expected waits: see [Frequency-based
trips](#frequency-based-trips) below.

\
[`library`](https://rdrr.io/r/base/library.html)`(`[`peabiru`](https://strategicprojects.github.io/peabiru-routing/r/)`)`\
`poa`` ``<-`` ``poa_sample``(`[`c`](https://rdrr.io/r/base/c.html)`(``"poa_osm.pbf"``, ``"poa_eptc.zip"``, ``"poa_trensurb.zip"``,`\
`                    ``"poa_points_of_interest.csv"``)``)`\
`poa_network`` ``<-`` `[`build_network`](../reference/build_network.md)`(``poa``, n_threads ``=`` ``2``)`\
`poi`` ``<-`` `[`read.csv`](https://rdrr.io/r/utils/read.table.html)`(`[`file.path`](https://rdrr.io/r/base/file.path.html)`(``poa``, ``"poa_points_of_interest.csv"``)``)`\
`poi``[``, `[`c`](https://rdrr.io/r/base/c.html)`(``"id"``, ``"lon"``, ``"lat"``)``]`\
`#>                                id       lon       lat`\
`#> 1                   public_market -51.22781 -30.02756`\
`#> 2             bus_central_station -51.21886 -30.02329`\
`#> 3                gasometer_museum -51.24095 -30.03404`\
`#> 4             santa_casa_hospital -51.22240 -30.03043`\
`#> 5                        townhall -51.22865 -30.02800`\
`#> 6                 piratini_palace -51.23068 -30.03363`\
`#> 7          metropolitan_cathedral -51.23003 -30.03371`\
`#> 8                farroupilha_park -51.21611 -30.03675`\
`#> 9       moinhos_de_vento_hospital -51.20857 -30.02491`\
`#> 10               farrapos_station -51.19762 -29.99772`\
`#> 11       iguatemi_shopping_center -51.16241 -30.02651`\
`#> 12 praia_de_belas_shopping_center -51.22875 -30.04995`\
`#> 13              beira_rio_stadium -51.23659 -30.06494`\
`#> 14                          ufrgs -51.22028 -30.03340`\
`#> 15                          pucrs -51.17607 -30.05797`\
`monday`` ``<-`` `[`as.POSIXct`](https://rdrr.io/r/base/as.POSIXlt.html)`(``"2019-05-13 14:00:00"``, tz ``=`` ``"America/Sao_Paulo"``)`

## The fastest trip

By default (`shortest_path = TRUE`) each pair of origin and destination
gets the fastest trip leaving within `time_window` minutes of the
departure time. The origins and destinations are paired row by row; a
single origin or destination is repeated to match the other.

\
`from`` ``<-`` ``poi``[``poi``$``id`` ``==`` ``"farrapos_station"``, ``]`\
`to`` ``<-`` ``poi``[``poi``$``id`` ``==`` ``"praia_de_belas_shopping_center"``, ``]`\
`trip`` ``<-`` `[`detailed_itineraries`](../reference/detailed_itineraries.md)`(`\
`  ``poa_network``, ``from``, ``to``,`\
`  mode ``=`` `[`c`](https://rdrr.io/r/base/c.html)`(``"WALK"``, ``"TRANSIT"``)``,`\
`  departure_datetime ``=`` ``monday``,`\
`  n_threads ``=`` ``2`\
`)`\
`trip``[``, `[`c`](https://rdrr.io/r/base/c.html)`(``"option"``, ``"departure_time"``, ``"total_duration"``, ``"segment"``, ``"mode"``,`\
`         ``"segment_duration"``, ``"wait"``, ``"distance"``, ``"route"``)``]`\
`#> Simple feature collection with 5 features and 9 fields`\
`#> Geometry type: LINESTRING`\
`#> Dimension:     XY`\
`#> Bounding box:  xmin: -51.24094 ymin: -30.05002 xmax: -51.19762 ymax: -29.99729`\
`#> Geodetic CRS:  WGS 84`\
`#>   option departure_time total_duration segment mode segment_duration wait`\
`#> 1      1       14:09:00           35.3       1 WALK              5.0  0.0`\
`#> 2      1       14:09:00           35.3       2 RAIL              6.6  1.0`\
`#> 3      1       14:09:00           35.3       3 WALK              4.0  0.0`\
`#> 4      1       14:09:00           35.3       4  BUS             10.4  4.4`\
`#> 5      1       14:09:00           35.3       5 WALK              3.9  0.0`\
`#>   distance  route                       geometry`\
`#> 1      306        LINESTRING (-51.1981 -29.99...`\
`#> 2     4796 LINHA1 LINESTRING (-51.19763 -29.9...`\
`#> 3      256        LINESTRING (-51.22827 -30.0...`\
`#> 4     4083    188 LINESTRING (-51.22926 -30.0...`\
`#> 5      228        LINESTRING (-51.22949 -30.0...`

The result is an `sf` data frame with one `LINESTRING` per leg, in WGS
84:

\
[`plot`](https://rdrr.io/r/graphics/plot.default.html)`(``trip``[``"mode"``]``, main ``=`` ``NULL``, key.pos ``=`` ``1``, lwd ``=`` ``3``)`

![The legs of the trip, coloured by mode: a short walk, a train ride, a
walk to the bus, a bus ride and a last
walk.](itineraries_files/figure-html/map-1.png)

## Alternatives

With `shortest_path = FALSE` the trips are routed with the
multi-criteria router (McRAPTOR) over `time_window` departure times
sampled in the window, and each sequence of routes gives one option, the
fastest of its kind. `suboptimal_minutes` keeps the options up to that
many minutes slower than the best.

\
`options`` ``<-`` `[`detailed_itineraries`](../reference/detailed_itineraries.md)`(`\
`  ``poa_network``, ``from``, ``to``,`\
`  mode ``=`` `[`c`](https://rdrr.io/r/base/c.html)`(``"WALK"``, ``"TRANSIT"``)``,`\
`  departure_datetime ``=`` ``monday``,`\
`  shortest_path ``=`` ``FALSE``,`\
`  suboptimal_minutes ``=`` ``10``,`\
`  drop_geometry ``=`` ``TRUE``,`\
`  n_threads ``=`` ``2`\
`)`\
`rides`` ``<-`` ``options``[``options``$``mode`` ``!=`` ``"WALK"``, ``]`\
`summary_of_options`` ``<-`` ``options``[``options``$``segment`` ``==`` ``1``,`\
`                              `[`c`](https://rdrr.io/r/base/c.html)`(``"option"``, ``"departure_time"``, ``"total_duration"``)``]`\
`summary_of_options``$``routes`` ``<-`` `[`tapply`](https://rdrr.io/r/base/tapply.html)`(``rides``$``route``, ``rides``$``option``, ``paste``,`\
`                                    collapse ``=`` ``" > "``)``[`[`as.character`](https://rdrr.io/r/base/character.html)`(``summary_of_options``$``option``)``]`\
`summary_of_options`\
`#> ``# A tibble: 16 × 4`\
`#>    option departure_time total_duration routes           `\
`#>     ``<int>`` ``<chr>``                   ``<dbl>`` ``<chr[1d]>``        `\
`#> `` 1``      1 14:08:16                 36   LINHA1 > 188     `\
`#> `` 2``      2 14:08:16                 43.1 LINHA1 > 179     `\
`#> `` 3``      3 14:08:16                 43.6 LINHA1 > 173     `\
`#> `` 4``      4 14:08:16                 43.7 LINHA1 > 186     `\
`#> `` 5``      5 14:08:16                 45.1 LINHA1 > 165     `\
`#> `` 6``      6 14:09:34                 46.8 LINHA1 > 187     `\
`#> `` 7``      7 14:01:30                 49.9 703 > 179        `\
`#> `` 8``      8 14:01:30                 50.3 703 > 173        `\
`#> `` 9``      9 14:01:30                 50.4 703 > 186        `\
`#> ``10``     10 14:01:30                 51.9 703 > 165        `\
`#> ``11``     11 14:09:34                 53.8 731 > 165        `\
`#> ``12``     12 14:09:34                 53.8 633 > 165        `\
`#> ``13``     13 14:09:34                 53.8 715 > 165        `\
`#> ``14``     14 14:09:34                 53.8 R62 > 165        `\
`#> ``15``     15 14:09:34                 55.5 LINHA1 > 274     `\
`#> ``16``     16 14:09:34                 50.5 LINHA1 > 274 > T7`

The first option walks all the way; the others ride the train and a bus,
or two buses.

With a `fare_structure` each option also gets its fare (`total_fare`)
and the fare paid by the end of each leg (`cumulative_fare`); see the
article on [fares](fares.md).

## Street edges and stops

`osm_link_ids = TRUE` adds, for each street leg, the ‘OpenStreetMap’ way
ids and the indices of the street network’s edges it goes along (the
`edge_index` of
[`street_network_to_sf()`](../reference/street_network_to_sf.md)), and
for each ride the stops where it boards and alights:

\
`ids`` ``<-`` `[`detailed_itineraries`](../reference/detailed_itineraries.md)`(`\
`  ``poa_network``, ``from``, ``to``,`\
`  mode ``=`` `[`c`](https://rdrr.io/r/base/c.html)`(``"WALK"``, ``"TRANSIT"``)``,`\
`  departure_datetime ``=`` ``monday``,`\
`  osm_link_ids ``=`` ``TRUE``,`\
`  n_threads ``=`` ``2`\
`)`\
`ids``$``osm_id_list`` ``<-`` `[`substr`](https://rdrr.io/r/base/substr.html)`(``ids``$``osm_id_list``, ``1``, ``30``)`\
`sf``::`[`st_drop_geometry`](https://r-spatial.github.io/sf/reference/st_geometry.html)`(``ids``)``[``, `[`c`](https://rdrr.io/r/base/c.html)`(``"segment"``, ``"mode"``, ``"osm_id_list"``,`\
`                              ``"board_stop_id"``, ``"alight_stop_id"``)``]`\
`#> ``# A tibble: 5 × 5`\
`#>   segment mode  osm_id_list                    board_stop_id     alight_stop_id `\
`#>     ``<int>`` ``<chr>`` ``<chr>``                          ``<chr>``             ``<chr>``          `\
`#> ``1``       1 WALK  [161220162]                    ``""``                ``""``             `\
`#> ``2``       2 RAIL  []                             ``"``poa_trensurb:FR``"`` ``"``poa_trensurb:…`\
`#> ``3``       3 WALK  [368222624, 367495947, 1291770 ``""``                ``""``             `\
`#> ``4``       4 BUS   []                             ``"``poa_eptc:1643``"``   ``"``poa_eptc:1535``"`\
`#> ``5``       5 WALK  [112414431, 233476414, 3265385 ``""``                ``""`

## Every origin to every destination

`all_to_all = TRUE` routes from each origin to each destination instead
of row by row. `drop_geometry = TRUE` leaves the lines out and returns a
table without geometry, and `output_dir` writes one CSV file per pair
instead of returning the result.

\
`places`` ``<-`` ``poi``[``1``:``3``, ``]`\
`all`` ``<-`` `[`detailed_itineraries`](../reference/detailed_itineraries.md)`(`\
`  ``poa_network``, ``places``, ``places``,`\
`  mode ``=`` ``"WALK"``,`\
`  all_to_all ``=`` ``TRUE``,`\
`  drop_geometry ``=`` ``TRUE``,`\
`  n_threads ``=`` ``2`\
`)`\
[`unique`](https://rdrr.io/r/base/unique.html)`(``all``[``, `[`c`](https://rdrr.io/r/base/c.html)`(``"from_id"``, ``"to_id"``, ``"total_duration"``, ``"total_distance"``)``]``)`\
`#> ``# A tibble: 9 × 4`\
`#>   from_id             to_id               total_duration total_distance`\
`#>   ``<chr>``               ``<chr>``                        ``<dbl>``          ``<int>`\
`#> ``1`` public_market       public_market                  0                2`\
`#> ``2`` public_market       bus_central_station           21.1           ``1``295`\
`#> ``3`` public_market       gasometer_museum              26.3           ``1``601`\
`#> ``4`` bus_central_station public_market                 21.1           ``1``281`\
`#> ``5`` bus_central_station bus_central_station            0.2             42`\
`#> ``6`` bus_central_station gasometer_museum              47             ``2``785`\
`#> ``7`` gasometer_museum    public_market                 26.3           ``1``598`\
`#> ``8`` gasometer_museum    bus_central_station           47             ``2``796`\
`#> ``9`` gasometer_museum    gasometer_museum               0.6             40`

## Frequency-based trips

A feed may give a trip by frequency (a vehicle every 10 minutes from
6:00 to 9:00, in the GTFS table `frequencies.txt`) rather than by
timetable. Such a trip has no departure to wait for, so on a network
that has any of them public transport itineraries are routed with
*expected* waits, by the search of
[`trip_options()`](../reference/trip_options.md), and with no random
draws:

- A vehicle of a frequency-based trip is boarded at its expected time: a
  minute (the minimum time to board, as for any ride) plus half the
  headway after the traveller reaches the stop, or half a headway after
  the period starts if that is later, as long as that is within the
  period. The ride then takes the times of the trip.
- Where `exact_times` is 1, the departures are scheduled ones
  (`start_time`, `start_time + headway_secs`, … before `end_time`),
  boarded as those of any scheduled trip; the trips with timetables of
  the same network are boarded as ever.
- With `shortest_path = TRUE` the itinerary is the fastest option of
  [`trip_options()`](../reference/trip_options.md) on total time over
  the departure minutes of `time_window` (within `max_fare` with a
  `fare_structure`). With `shortest_path = FALSE` the alternatives are
  the trip by the street mode alone and the fastest trip of each
  departure minute (with a `fare_structure`, the trips of each minute
  that no other beats on both time and fare), one per sequence of
  routes. Trips slower than the best of their minute are not kept, so
  `suboptimal_minutes` must be 0.
- Turn restrictions are read as OpenStreetMap states them, so no pair
  depends on the searches that ran before.

Every other argument works as on a network of timetables: the modes of
access and egress, the limits, `max_rides`, fares, `osm_link_ids`,
`ride_details`, `output_dir` and the scenarios.

The result has one more column, `expected_wait`, after `wait`: `TRUE`
for a ride boarded at an expected time, whose `wait` is the expected one
and which starts at an expected time, not at a timetabled departure. A
message (of class `peabiru_expected_wait`) says so once per call. On the
São Paulo sample, between two of its points:

\
`spo`` ``<-`` `[`system.file`](https://rdrr.io/r/base/system.file.html)`(``"extdata/spo"``, package ``=`` ``"peabiru"``)`\
`spo_network`` ``<-`` `[`build_network`](../reference/build_network.md)`(``spo``, n_threads ``=`` ``2``)`\
`spo_points`` ``<-`` `[`read.csv`](https://rdrr.io/r/utils/read.table.html)`(`[`file.path`](https://rdrr.io/r/base/file.path.html)`(``spo``, ``"spo_points.csv"``)``)`\
`trip`` ``<-`` `[`detailed_itineraries`](../reference/detailed_itineraries.md)`(`\
`  ``spo_network``, ``spo_points``[``1``, ``]``, ``spo_points``[``14``, ``]``,`\
`  mode ``=`` `[`c`](https://rdrr.io/r/base/c.html)`(``"WALK"``, ``"TRANSIT"``)``,`\
`  departure_datetime ``=`` ``monday``,`\
`  drop_geometry ``=`` ``TRUE`\
`)`\
`#> The network has frequency-based trips: a ride on one of them is boarded at its expected time, so its wait is an expected value (the minimum time to board plus half the headway), not the wait for a timetabled departure. The column expected_wait marks these rides; the result is the same on every call.`\
[`as.data.frame`](https://rdrr.io/r/base/as.data.frame.html)`(``trip``[``, `[`c`](https://rdrr.io/r/base/c.html)`(``"departure_time"``, ``"total_duration"``, ``"segment"``, ``"mode"``,`\
`                       ``"segment_duration"``, ``"wait"``, ``"expected_wait"``, ``"route"``)``]``)`\
`#>   departure_time total_duration segment   mode segment_duration wait`\
`#> 1       14:00:00             22       1   WALK             14.7    0`\
`#> 2       14:00:00             22       2 SUBWAY              1.9    2`\
`#> 3       14:00:00             22       3   WALK              3.4    0`\
`#>   expected_wait    route`\
`#> 1         FALSE         `\
`#> 2          TRUE METRÔ L1`\
`#> 3         FALSE`

The metro line runs every two minutes: the wait is the minute to board
and half the headway. The result is the same on every call and with any
number of threads. The travel time matrices of the same network draw
departures at random and report percentiles of the travel times they
find (see [Travel time matrices](travel-time-matrices.md)), so their
times need not equal an itinerary’s total. With `ride_details = TRUE`,
the `trip_id` of such a ride is the trip of `frequencies.txt` that gives
its times. Itineraries without public transport are the same on any
network, and have no such column.

## Trip options

To see every trip worth considering between two points, faster or
cheaper, with fewer transfers or less walking, and not only the fastest
one, see [`trip_options()`](../reference/trip_options.md), peabiru’s own
multi-criteria planner: [Trip options](trip-options.md).
