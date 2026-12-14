# Loading demand on public transport

[`assign_demand()`](../reference/assign_demand.md) takes a table of
demand, trips between pairs of points in a period, and loads it on the
public transport of a network: how many passengers each trip pattern
carries between consecutive stops, how many board, alight and transfer
at each stop, the totals of each route, and what became of the demand of
each pair.

## What is loaded

There are two methods; this section and the next ones are about the
default, `method = "shortest"`, and [the other](#two-methods) comes
after. The trips of a pair are spread evenly over the departure minutes
of the time window, and the trips of a minute all take the fastest trip
that leaves at that minute: the trip
[`expanded_travel_time_matrix()`](../reference/expanded_travel_time_matrix.md)
reports for it. It is an all-or-nothing assignment per departure minute,
and three things it leaves out matter when reading its loads:

- Vehicles have no capacity in where the demand goes. A segment is
  loaded with every passenger whose fastest trip rides it, however many;
  with `capacity`, the tables also say where the loads exceed what the
  vehicles carry ([below](#load-against-capacity)), without moving
  anyone, and with `capacity_limit = TRUE` those who do not fit are left
  at the stop ([capacity as a limit](#capacity-as-a-limit)).
- Travel times do not change with the loads: no crowding (beyond the
  waits of those left at a full vehicle with `capacity_limit = TRUE`).
- The passengers of a pair are not divided among lines that would serve
  them about as well. Two lines share the demand of a pair only as far
  as each is the fastest at some departure minute, so of two lines along
  the same street the loads can sit on one.

Where the fastest trip of a minute rides no vehicle (walking all the way
is as fast or faster), the trips of that minute are `direct` and load
nothing; where there is no trip within the limits (`max_trip_duration`,
`max_walk_time`, `max_rides`), they are `unassigned`.

On a network with frequency-based trips (`frequencies.txt`), as the
sample of Sao Paulo used here, nothing is drawn at random: a vehicle is
boarded after its expected wait, half a headway, as in
[`trip_options()`](../reference/trip_options.md), so the result is the
same every time.

## An example

The demand is a table with `from_id`, `to_id` and `trips`; the ids are
those of the points. Here, from every sample point to every other, as
many trips as a made-up rule gives:

\
`n`` ``<-`` `[`nrow`](https://rdrr.io/r/base/nrow.html)`(``points``)`\
`demand`` ``<-`` `[`expand.grid`](https://rdrr.io/r/base/expand.grid.html)`(``i ``=`` `[`seq_len`](https://rdrr.io/r/base/seq.html)`(``n``)``, j ``=`` `[`seq_len`](https://rdrr.io/r/base/seq.html)`(``n``)``)`\
`demand`` ``<-`` ``demand``[``demand``$``i`` ``!=`` ``demand``$``j``, ``]`\
`demand`` ``<-`` `[`data.frame`](https://rdrr.io/r/base/data.frame.html)`(`\
`  from_id ``=`` ``points``$``id``[``demand``$``i``]``,`\
`  to_id ``=`` ``points``$``id``[``demand``$``j``]``,`\
`  trips ``=`` ``5`` ``+`` ``(``demand``$``i`` ``*`` ``7`` ``+`` ``demand``$``j`` ``*`` ``3``)`` `[`%%`](https://rdrr.io/r/base/Arithmetic.html)` ``20`\
`)`\
\
`loads`` ``<-`` `[`assign_demand`](../reference/assign_demand.md)`(`\
`  ``network``, ``demand``, ``points``, ``points``,`\
`  departure_datetime ``=`` ``departure``,`\
`  time_window ``=`` ``60``,`\
`  n_threads ``=`` ``2`\
`)`\
[`names`](https://rdrr.io/r/base/names.html)`(``loads``)`\
`#> [1] "segments" "stops"    "routes"   "pairs"`

The table of pairs has one row per row of the demand, and tells what
became of it. `travel_time`, `rides`, `wait_time`, `walk_time` and
`ride_time` are means over the assigned trips, in minutes:

\
`pairs`` ``<-`` ``loads``$``pairs`\
[`colSums`](https://rdrr.io/r/base/colSums.html)`(``pairs``[``, `[`c`](https://rdrr.io/r/base/c.html)`(``"trips"``, ``"assigned"``, ``"direct"``, ``"unassigned"``)``]``)`\
`#>      trips   assigned     direct unassigned `\
`#>  10290.000   4137.533   6152.467      0.000`\
[`head`](https://rdrr.io/r/utils/head.html)`(``pairs``[``pairs``$``assigned`` ``>`` ``0``, ``-``(``1``:``2``)``]``, ``3``)`\
`#> ``# A tibble: 3 × 9`\
`#>   trips assigned direct unassigned travel_time rides wait_time walk_time`\
`#>   ``<dbl>``    ``<dbl>``  ``<dbl>``      ``<dbl>``       ``<dbl>`` ``<dbl>``     ``<dbl>``     ``<dbl>`\
`#> ``1``     6      5.9  0.1            0        21.9     1      2.00      18  `\
`#> ``2``    20     19.7  0.333          0        28.1     1      4.08      21.8`\
`#> ``3``    21     21    0              0        26.9     1      2.02      21.2`\
`#> ``# ℹ 1 more variable: ride_time <dbl>`

## Loads along a line

The table of segments has one row per trip pattern and pair of
consecutive stops with passengers. `pattern` and `stop_sequence` are
those of the table `pattern_stops` of
[`transit_patterns()`](../reference/transit_patterns.md) (see
`vignette("network-inspection")`), so joining the two gives the load
along a pattern, stop by stop, with the segments nobody rides as well.
For the pattern with the most passenger-segments:

\
`segments`` ``<-`` ``loads``$``segments`\
`busiest`` ``<-`` `[`names`](https://rdrr.io/r/base/names.html)`(`[`which.max`](https://rdrr.io/r/base/which.min.html)`(`[`tapply`](https://rdrr.io/r/base/tapply.html)`(``segments``$``load``, ``segments``$``pattern``, ``sum``)``)``)`\
\
`stops`` ``<-`` `[`transit_patterns`](../reference/transit_patterns.md)`(``network``)``$``pattern_stops`\
`line`` ``<-`` `[`merge`](https://rdrr.io/r/base/merge.html)`(``stops``[``stops``$``pattern`` ``==`` ``busiest``, ``]``,`\
`              ``segments``[``, `[`c`](https://rdrr.io/r/base/c.html)`(``"pattern"``, ``"stop_sequence"``, ``"load"``)``]``,`\
`              all.x ``=`` ``TRUE``)`\
`line``$``load``[`[`is.na`](https://rdrr.io/r/base/NA.html)`(``line``$``load``)``]`` ``<-`` ``0`\
`line`` ``<-`` ``line``[`[`order`](https://rdrr.io/r/base/order.html)`(``line``$``stop_sequence``)``, ``]`\
`line``[``9``:``14``, `[`c`](https://rdrr.io/r/base/c.html)`(``"pattern"``, ``"stop_sequence"``, ``"stop_id"``, ``"load"``)``]`\
`#>    pattern stop_sequence        stop_id     load`\
`#> 9       26             9 spo_gtfs:18989   0.0000`\
`#> 10      26            10 spo_gtfs:18862   0.0000`\
`#> 11      26            11 spo_gtfs:18863 152.2833`\
`#> 12      26            12 spo_gtfs:18868 827.7333`\
`#> 13      26            13 spo_gtfs:19000 759.7167`\
`#> 14      26            14 spo_gtfs:18870   0.0000`

The load of a row is that of the segment that starts at its stop and
ends at the next one, so the last stop of a pattern has none. It is the
passengers of the whole time window, all the vehicles of the pattern
together: divide by the departures of the pattern in the window (from
[`transit_supply()`](../reference/transit_supply.md)) for a mean load
per vehicle.

## Stops and routes

\
[`head`](https://rdrr.io/r/utils/head.html)`(``loads``$``stops``[`[`order`](https://rdrr.io/r/base/order.html)`(``-``loads``$``stops``$``boardings``)``, ``]``, ``3``)`\
`#> ``# A tibble: 3 × 5`\
`#>   stop_id        boardings alightings transfers_in first_boardings`\
`#>   ``<chr>``              ``<dbl>``      ``<dbl>``        ``<dbl>``           ``<dbl>`\
`#> ``1`` spo_gtfs:18869      806.       743.         340.            465.`\
`#> ``2`` spo_gtfs:19000      749.       756.         327.            422 `\
`#> ``3`` spo_gtfs:18870      727.       760.           0             727.`\
`routes`` ``<-`` ``loads``$``routes``[`[`order`](https://rdrr.io/r/base/order.html)`(``-``loads``$``routes``$``boardings``)``, ``]`\
[`head`](https://rdrr.io/r/utils/head.html)`(``routes``[``, `[`c`](https://rdrr.io/r/base/c.html)`(``"route_id"``, ``"direction_id"``, ``"boardings"``, ``"passenger_hours"``, ``"max_load"``)``]``, ``3``)`\
`#> ``# A tibble: 3 × 5`\
`#>   route_id direction_id boardings passenger_hours max_load`\
`#>   ``<chr>``           ``<int>``     ``<dbl>``           ``<dbl>``    ``<dbl>`\
`#> ``1`` METRÔ L1            0     ``1``201             54.1     828.`\
`#> ``2`` METRÔ L1            1     ``1``114.            53.0     799.`\
`#> ``3`` METRÔ L3            1      993.            68.2     763.`

`transfers_in` are the boardings that follow another ride and
`first_boardings` those that start a trip. `max_load` is the largest
load of the route and direction between two consecutive stops, its
patterns added up where they run between the same two stops, and
`max_load_from_stop_id` and `max_load_to_stop_id` say where.
`passenger_km` needs the length of the segments (`shape_dist` of
`pattern_stops`), and is `NA` where a pattern with passengers has none.

The tables add up, to the rounding of sums of floating-point numbers:

\
[`all.equal`](https://rdrr.io/r/base/all.equal.html)`(`[`sum`](https://rdrr.io/r/base/sum.html)`(``loads``$``stops``$``first_boardings``)``, `[`sum`](https://rdrr.io/r/base/sum.html)`(``pairs``$``assigned``)``)`\
`#> [1] TRUE`\
[`all.equal`](https://rdrr.io/r/base/all.equal.html)`(`[`sum`](https://rdrr.io/r/base/sum.html)`(``loads``$``stops``$``boardings``)``, `[`sum`](https://rdrr.io/r/base/sum.html)`(``loads``$``routes``$``boardings``)``)`\
`#> [1] TRUE`\
[`all.equal`](https://rdrr.io/r/base/all.equal.html)`(``pairs``$``assigned`` ``+`` ``pairs``$``direct`` ``+`` ``pairs``$``unassigned``, ``pairs``$``trips``)`\
`#> [1] TRUE`

## The load of each trip

The segments add up all the vehicles of a pattern in the window. To see
which vehicle runs full, ask for the table `trips` with `by_trip = TRUE`
(method `"shortest"` only): one row per trip and segment with
passengers.

\
`by_trip`` ``<-`` `[`assign_demand`](../reference/assign_demand.md)`(`\
`  ``network``, ``demand``, ``points``, ``points``,`\
`  departure_datetime ``=`` ``departure``,`\
`  time_window ``=`` ``60``,`\
`  by_trip ``=`` ``TRUE``,`\
`  n_threads ``=`` ``2`\
`)`\
`trips`` ``<-`` ``by_trip``$``trips`\
[`head`](https://rdrr.io/r/utils/head.html)`(``trips``[`[`order`](https://rdrr.io/r/base/order.html)`(``-``trips``$``load``)``,`\
`           `[`c`](https://rdrr.io/r/base/c.html)`(``"route_id"``, ``"trip_id"``, ``"frequency_start"``, ``"from_stop_id"``, ``"to_stop_id"``, ``"load"``)``]``, ``4``)`\
`#> ``# A tibble: 4 × 6`\
`#>   route_id trip_id    frequency_start from_stop_id   to_stop_id      load`\
`#>   ``<chr>``    ``<chr>``                ``<int>`` ``<chr>``          ``<chr>``          ``<dbl>`\
`#> ``1`` METRÔ L1 METRÔ L1-1           ``50``400 spo_gtfs:19000 spo_gtfs:18868  707.`\
`#> ``2`` METRÔ L1 METRÔ L1-0           ``50``400 spo_gtfs:18868 spo_gtfs:19000  707.`\
`#> ``3`` METRÔ L1 METRÔ L1-0           ``50``400 spo_gtfs:19000 spo_gtfs:18870  656.`\
`#> ``4`` METRÔ L1 METRÔ L1-1           ``50``400 spo_gtfs:18870 spo_gtfs:19000  641.`

On a timetable, each row is one vehicle: `departure` is its time at
`from_stop_id` (as in the table `stop_times` of
[`transit_patterns()`](../reference/transit_patterns.md), to which the
rows join by `pattern`, `trip_id` and `stop_sequence`) and `load` the
passengers it carries to the next stop. The trips of the Sao Paulo
sample all run by frequency: such a trip is a template that vehicles
repeat during each period of `frequencies.txt`, boarded at its expected
time rather than on a given vehicle, so its rows are per period
(`frequency_start`), all the vehicles of the period that the trips of
the window ride together, and `departure` counts from the start of each
vehicle. The load per vehicle of such a trip is not known.

The other four tables are the same with and without `by_trip`, and the
trips add up to the segments:

\
`per_segment`` ``<-`` `[`aggregate`](https://rdrr.io/r/stats/aggregate.html)`(``load`` ``~`` ``pattern`` ``+`` ``stop_sequence``, data ``=`` ``trips``, FUN ``=`` ``sum``)`\
`per_segment`` ``<-`` ``per_segment``[`[`order`](https://rdrr.io/r/base/order.html)`(``per_segment``$``pattern``, ``per_segment``$``stop_sequence``)``, ``]`\
[`all.equal`](https://rdrr.io/r/base/all.equal.html)`(``per_segment``$``load``, ``loads``$``segments``$``load``)`\
`#> [1] TRUE`

## Two methods

What was loaded above is `method = "shortest"`, the default: the
timetable decides. The other method, `method = "frequency_share"`, reads
the service of the time window as lines with frequencies, and a
traveller follows a strategy instead of a trip (Spiess and Florian,
1989):

- Each trip pattern with departures in the window is a line. Its
  frequency is the number of its trips that leave their first stop in
  the window (as [`transit_supply()`](../reference/transit_supply.md)
  counts them) over the length of the window; its times between stops
  are the means of those of these trips. A trip of `frequencies.txt`
  counts, for each of its periods, the part of the period inside the
  window over its headway.
- At a stop, a traveller boards the first vehicle to come of a set of
  attractive lines, the set that makes the expected time to the
  destination least. The fastest line from the stop is always in it;
  another is when riding it takes less than the expected time, wait
  included, of the better ones together. The wait is 60 s, as at every
  boarding of the other method, plus `wait_factor` times the headway of
  the lines of the set together (0.5 by default: half of it, vehicles
  evenly spaced; 1 for vehicles that come at random).
- The passengers at a stop are shared among its attractive lines in
  proportion to their frequencies.
- The streets, the walks between stops and the limits (`max_walk_time`,
  `max_rides`, at most 8 here) are those of the other method.
  `max_trip_duration` limits the expected time of the pair.

All the trips of a pair follow one strategy, so in the table of pairs a
pair is whole in `assigned`, in `direct` (the access mode all the way
takes no longer than the expected time of the best strategy) or in
`unassigned`, and its times and rides are expected values: a pair whose
strategy rides one vehicle half of the time and two the other half has
1.5 `rides`.

The same demand by both methods, route by route:

\
`shared`` ``<-`` `[`assign_demand`](../reference/assign_demand.md)`(`\
`  ``network``, ``demand``, ``points``, ``points``,`\
`  method ``=`` ``"frequency_share"``,`\
`  departure_datetime ``=`` ``departure``,`\
`  time_window ``=`` ``60``,`\
`  n_threads ``=`` ``2`\
`)`\
[`rbind`](https://rdrr.io/r/base/cbind.html)`(``shortest ``=`` `[`colSums`](https://rdrr.io/r/base/colSums.html)`(``loads``$``pairs``[``, `[`c`](https://rdrr.io/r/base/c.html)`(``"assigned"``, ``"direct"``, ``"unassigned"``)``]``)``,`\
`      frequency_share ``=`` `[`colSums`](https://rdrr.io/r/base/colSums.html)`(``shared``$``pairs``[``, `[`c`](https://rdrr.io/r/base/c.html)`(``"assigned"``, ``"direct"``, ``"unassigned"``)``]``)``)`\
`#>                 assigned   direct unassigned`\
`#> shortest        4137.533 6152.467          0`\
`#> frequency_share 4174.000 6116.000          0`\
\
`columns`` ``<-`` `[`c`](https://rdrr.io/r/base/c.html)`(``"route_id"``, ``"direction_id"``, ``"boardings"``, ``"max_load"``)`\
`both`` ``<-`` `[`merge`](https://rdrr.io/r/base/merge.html)`(``loads``$``routes``[``, ``columns``]``, ``shared``$``routes``[``, ``columns``]``,`\
`              by ``=`` `[`c`](https://rdrr.io/r/base/c.html)`(``"route_id"``, ``"direction_id"``)``, all ``=`` ``TRUE``,`\
`              suffixes ``=`` `[`c`](https://rdrr.io/r/base/c.html)`(``"_shortest"``, ``"_share"``)``)`\
`both``[`[`order`](https://rdrr.io/r/base/order.html)`(``-``both``$``boardings_share``)``, ``]`\
`#>   route_id direction_id boardings_shortest max_load_shortest boardings_share`\
`#> 4 METRÔ L1            0          1201.0000          827.7333        1216.000`\
`#> 5 METRÔ L1            1          1113.8333          799.0833        1118.000`\
`#> 7 METRÔ L3            1           992.6333          762.8167        1026.000`\
`#> 6 METRÔ L3            0           904.8833          679.7500         916.000`\
`#> 1  2002-10            0           534.6833          431.9000         542.375`\
`#> 2  2161-10            0            69.3000           69.3000          56.000`\
`#> 3  5290-10            0                 NA                NA           2.625`\
`#> 8 METRÔ L4            0             3.8000            3.8000              NA`\
`#>   max_load_share`\
`#> 4        839.000`\
`#> 5        802.000`\
`#> 7        776.000`\
`#> 6        685.000`\
`#> 1        441.000`\
`#> 2         56.000`\
`#> 3          2.625`\
`#> 8             NA`

On this sample the two agree closely, as they should: its trips are
frequency-based, which both methods board after the same expected wait,
and almost every pair of stops is served by one line. They part where
lines run in parallel, and for two reasons that pull apart:

- with `"shortest"`, a traveller knows the timetable and takes, at each
  departure minute, the trip that arrives first, so every line that is
  the fastest at some minute gets the demand of that minute, a slow line
  included when it happens to leave next;
- with `"frequency_share"`, a traveller knows only how often each line
  passes, takes the first vehicle of the attractive lines, and never a
  line whose ride is longer than the expected time of the others; among
  the attractive ones the demand follows the frequencies, whichever
  would have arrived first.

## Which method

`"shortest"` suits a service with few departures, which travellers look
up before leaving, and transfers that are timed: it loads each departure
minute on the trip the timetable gives, and its times are those of
[`expanded_travel_time_matrix()`](../reference/expanded_travel_time_matrix.md).
`"frequency_share"` suits frequent lines that run in parallel, where
travellers go to the stop and take what comes first; it depends on the
timetable only through the number of departures of each pattern in the
window and their mean times. What it loses is the timetable itself: a
line with two departures in an hour is a line every 30 minutes whenever
they leave, a connection that the timetable holds is a wait of half a
headway like any other, and a trip that left its first stop before the
window does not count, even if it passes later.

Neither method moves passengers for capacity on its own: vehicles are
never full and travel times do not change with the loads. `capacity`
reports the load against what the vehicles carry, for both methods
([next](#load-against-capacity)); with `"shortest"`,
`capacity_limit = TRUE` also leaves at the stop those who do not fit.

Reference: Spiess, H. and Florian, M. (1989). Optimal strategies: a new
assignment model for transit networks. *Transportation Research Part B:
Methodological*, 23(2), 83-102.
[doi:10.1016/0191-2615(89)90034-9](https://doi.org/10.1016/0191-2615(89)90034-9)

## Load against capacity

`capacity` gives the passengers a vehicle carries: one number for every
route, or a table with `capacity` and either `route_id` (and maybe
`direction_id`: 0 or 1, `NA` for both directions) or `mode` (`"BUS"`,
`"SUBWAY"`, `"RAIL"`…). A row of a route and direction comes before one
of the route, which comes before one of its mode. With it, `segments`
and `trips` end with `capacity` and `load_factor`, and `routes` with
`max_load_factor` and the two stops where it is; `stops` and `pairs` do
not change, nor do the other columns.

Where the demand goes does not change either: the loads are what
travellers would choose with room for all, and a `load_factor` above 1
says where they would not fit. Nobody is left at the stop, sent to
another line or slowed down by a full vehicle, unless the capacity is a
limit ([below](#capacity-as-a-limit)).

\
`capacity`` ``<-`` `[`data.frame`](https://rdrr.io/r/base/data.frame.html)`(``mode ``=`` `[`c`](https://rdrr.io/r/base/c.html)`(``"SUBWAY"``, ``"BUS"``)``, capacity ``=`` `[`c`](https://rdrr.io/r/base/c.html)`(``1200``, ``80``)``)`\
`loaded`` ``<-`` `[`assign_demand`](../reference/assign_demand.md)`(`\
`  ``network``, ``demand``, ``points``, ``points``,`\
`  departure_datetime ``=`` ``departure``,`\
`  time_window ``=`` ``60``,`\
`  by_trip ``=`` ``TRUE``,`\
`  capacity ``=`` ``capacity``,`\
`  n_threads ``=`` ``2`\
`)`\
`routes`` ``<-`` ``loaded``$``routes`\
[`head`](https://rdrr.io/r/utils/head.html)`(``routes``[`[`order`](https://rdrr.io/r/base/order.html)`(``-``routes``$``max_load_factor``)``,`\
`            `[`c`](https://rdrr.io/r/base/c.html)`(``"route_id"``, ``"direction_id"``, ``"max_load"``, ``"max_load_factor"``,`\
`              ``"max_load_factor_from_stop_id"``, ``"max_load_factor_to_stop_id"``)``]``, ``3``)`\
`#> ``# A tibble: 3 × 6`\
`#>   route_id direction_id max_load max_load_factor max_load_factor_from_stop_id`\
`#>   ``<chr>``           ``<int>``    ``<dbl>``           ``<dbl>`` ``<chr>``                       `\
`#> ``1`` 2002-10             0    432.           0.491  spo_gtfs:6714596            `\
`#> ``2`` 2161-10             0     69.3          0.144  spo_gtfs:8000224            `\
`#> ``3`` METRÔ L3            0    680.           0.023``6`` spo_gtfs:18867              `\
`#> ``# ℹ 1 more variable: max_load_factor_to_stop_id <chr>`\
`trips`` ``<-`` ``loaded``$``trips`\
[`head`](https://rdrr.io/r/utils/head.html)`(``trips``[`[`order`](https://rdrr.io/r/base/order.html)`(``-``trips``$``load_factor``)``,`\
`           `[`c`](https://rdrr.io/r/base/c.html)`(``"route_id"``, ``"frequency_start"``, ``"from_stop_id"``, ``"load"``, ``"capacity"``,`\
`             ``"load_factor"``)``]``, ``3``)`\
`#> ``# A tibble: 3 × 6`\
`#>   route_id frequency_start from_stop_id      load capacity load_factor`\
`#>   ``<chr>``              ``<int>`` ``<chr>``            ``<dbl>``    ``<dbl>``       ``<dbl>`\
`#> ``1`` 2002-10            ``50``400 spo_gtfs:6714596 246.       480       0.513`\
`#> ``2`` 2002-10            ``46``800 spo_gtfs:6714596 186.       400       0.464`\
`#> ``3`` 2161-10            ``43``200 spo_gtfs:8000224  26.6      160       0.166`

`load_factor` is `load / capacity`, and `capacity` is the vehicle’s
capacity times the vehicles that the load is spread over:

- With `"shortest"`, on a segment: the vehicles of the pattern that
  leave its first stop between the first and the last vehicle with
  passengers there, those in between without passengers included. A row
  of `trips` of a timetable is one vehicle. The vehicles of a period of
  a frequency-based trip are one per headway from the start of the
  period, and a passenger boarded at an expected time is on the vehicle
  of the headway its departure falls in: the period counts its vehicles
  from the first to the last with passengers there, those in between
  included, a whole number of them (above, the 6 vehicles of 80
  passengers, 480 in all, of the period from 14:00 of `2002-10` at
  `spo_gtfs:6714596`).
- With `"frequency_share"`, on every segment of a pattern: its
  departures in the window, as its frequency counts them.
- `max_load_factor` is the largest, over the pairs of consecutive stops
  of the route and direction, of the load of its patterns there over
  their capacity there.

A route without a capacity (a table that leaves it out) has the new
columns `NA`, never zero, and so does a segment whose vehicles include
one without. The table’s `route_id` must be routes of the network; a
capacity must be a positive number.

### Capacity as a limit

With `capacity_limit = TRUE` (method `"shortest"`), a vehicle takes no
more than its capacity. The trips are first loaded as above; the
vehicles are then followed in time order. At each departure from a stop,
the passengers on board keep their places, and the room left goes to
those who want to board in the order they reached the stop (those who
reached it at the same moment share it in proportion to their number).
Those left behind go on from that stop at that moment by the fastest
trip the timetable then offers, never on a vehicle that refused them: a
later vehicle of the same line, another line (with a walk to another
stop if need be), or a walk to the destination, with at most `max_rides`
vehicles in the whole trip. They do not foresee crowding and can be
refused again. Those who cannot arrive within `max_trip_duration` of
their departure are `not_served`; the rides they made stay in the loads.

A trip of a timetable is one vehicle. The vehicles of a period of a
frequency-based trip are counted one per headway from the start of the
period: a passenger boarded at an expected time is on the vehicle of the
headway the departure falls in, a boarding there is decided at its own
moment, when the vehicle has room on every segment of the ride, and the
next vehicle of the line comes a headway later. Vehicles without a
capacity take everyone.

`segments`, `stops`, `routes` and `trips` end with `denied_boardings`,
the boardings refused for lack of room (a traveller refused twice counts
twice), and `denied_travellers`, the travellers refused there, each
counted once however many vehicles refused it: at the boarding of the
segment, at the stop, by the vehicles of the route and direction, by the
trip (the vehicles of the period) at `from_stop_id`. It is at most
`denied_boardings`, and equal where nobody was refused twice. A
traveller refused at two stops counts at both stops and once in `pairs`:
over the stops, `denied_travellers` adds up to the `denied` of `pairs`
plus, for each traveller, the stops after the first where it was
refused. `pairs` end with `denied` (the trips refused at least once),
`not_served` (part of `assigned`) and `extra_time`, the mean minutes the
trips served took beyond their trip without the limit. The five times of
`pairs` are then means over the trips served, as travelled. Here with
smaller vehicles, so that some are full:

\
`small`` ``<-`` `[`data.frame`](https://rdrr.io/r/base/data.frame.html)`(``mode ``=`` `[`c`](https://rdrr.io/r/base/c.html)`(``"SUBWAY"``, ``"BUS"``)``, capacity ``=`` `[`c`](https://rdrr.io/r/base/c.html)`(``300``, ``20``)``)`\
`limited`` ``<-`` `[`assign_demand`](../reference/assign_demand.md)`(`\
`  ``network``, ``demand``, ``points``, ``points``,`\
`  departure_datetime ``=`` ``departure``,`\
`  time_window ``=`` ``60``,`\
`  capacity ``=`` ``small``,`\
`  capacity_limit ``=`` ``TRUE``,`\
`  n_threads ``=`` ``2`\
`)`\
`st`` ``<-`` ``limited``$``stops`\
[`head`](https://rdrr.io/r/utils/head.html)`(``st``[`[`order`](https://rdrr.io/r/base/order.html)`(``-``st``$``denied_boardings``, ``st``$``stop_id``)``,`\
`        `[`c`](https://rdrr.io/r/base/c.html)`(``"stop_id"``, ``"boardings"``, ``"denied_boardings"``, ``"denied_travellers"``)``]``, ``3``)`\
`#> ``# A tibble: 3 × 4`\
`#>   stop_id            boardings denied_boardings denied_travellers`\
`#>   ``<chr>``                  ``<dbl>``            ``<dbl>``             ``<dbl>`\
`#> ``1`` spo_gtfs:6714596       144.            663.              266.  `\
`#> ``2`` spo_gtfs:670016667     121.             56.2              43.8 `\
`#> ``3`` spo_gtfs:8000224        67.8             4.38              4.38`\
`p`` ``<-`` ``limited``$``pairs`\
`hit`` ``<-`` ``p``[``p``$``denied`` ``>`` ``0``, ``]`\
[`c`](https://rdrr.io/r/base/c.html)`(``refused ``=`` `[`sum`](https://rdrr.io/r/base/sum.html)`(``hit``$``denied``)``, assigned ``=`` `[`sum`](https://rdrr.io/r/base/sum.html)`(``p``$``assigned``)``, not_served ``=`` `[`sum`](https://rdrr.io/r/base/sum.html)`(``p``$``not_served``)``)`\
`#>    refused   assigned not_served `\
`#>   313.8333  4137.5333     0.0000`\
[`summary`](https://rdrr.io/r/base/summary.html)`(``hit``$``extra_time``)`\
`#>     Min.  1st Qu.   Median     Mean  3rd Qu.     Max. `\
`#>  0.06517  0.73944  8.16201  6.96113 10.52230 26.63528`

When nobody is refused the tables are those without the limit, the new
columns at 0 (the vehicles of frequency periods are counted the same way
with and without the limit). Otherwise they are added up again from the
trips, so the loads of pairs never refused can differ from those without
the limit in the last digits. Every boarding comes after the moment it
is decided, so one pass in time order gives the result, whatever
`n_threads`; the time grows with the travellers refused, each of whom is
routed again.

## Size and time

Each origin is searched once for all its destinations, so the time grows
with the number of origins that have demand, not with the number of
pairs, and the tables are the same whatever `n_threads`. Origins and
destinations can be the same table of zones; points without demand cost
nothing. With `method = "frequency_share"` each destination is worked
out once for all its origins, so the time grows with the number of
destinations that have demand.
