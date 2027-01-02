# Compared with r5r and r5py

[r5r](https://ipea.github.io/r5r/) is the R interface to
[R5](https://github.com/conveyal/r5), Conveyal's routing engine in Java,
developed at Ipea; [r5py](https://r5py.readthedocs.io) is a Python wrapper of
the same engine. peabiru is an independent package with an engine of its
own, written in Rust. This is the one page of the documentation that
compares them: what peabiru shares with r5r, where it differs, and how to
move a script over.

## What is shared

- **The routing model.** peabiru's engine is a port of R5 7.6, the version
  r5r 2.5.0 runs: the street network built from OpenStreetMap, the transit
  layer built from GTFS, the searches, the Monte Carlo draws of
  frequency-based feeds, the decay functions, the fare router.
- **The fine print of the model.** Details that other pages state as plain
  facts about peabiru are R5's: the multi-criteria router (McRAPTOR) used
  with fares and for alternative itineraries, and its sampling of departure
  times; the fare rules (R5's rule-based in-routing fare calculator), with
  fares read as 32-bit floats; the levels of traffic stress; the limits
  (5,000 destinations for the expanded and arrival matrices, egress
  searched up to 5 km by bicycle or 30 minutes by car); elevations in
  16-bit decimetres and car speeds in 16-bit centimetres per second; the
  checks of the GTFS feeds (those of gtfs-lib, R5's GTFS library); and the
  numbers in the files of `output_dir`, written as Java writes a `double`
  (`2.0`, `1.0E-4`).
- **The vocabulary.** The functions peabiru has in common with r5r have
  the same names, and their arguments the same names, order and defaults,
  apart from the items listed below.
- **The results.** For the same call, peabiru and r5r 2.5.0 return the same
  rows, in the same order, with the same values, including the last bit of
  the accessibility values. This is checked in peabiru's repository, not
  assumed: `bench/compare/py_parity.py` runs 130 calls through both packages
  on r5r's two sample cities (Porto Alegre and Sao Paulo) and compares
  every value; `bench/compare/py_output_dir.py` compares the files written
  with `output_dir` byte for byte (151 files); `bench/compare/py_formals.py`
  compares the arguments and defaults of every function (209 arguments);
  and `bench/compare/py_argument_errors.py` checks the cases of invalid
  arguments shared by the R, Python and JavaScript packages. On the larger
  examples of this documentation the two also agree where they were
  compared: in [Recife](example-recife-caruaru.md), the 17 cells of Boa
  Viagem without a car route have none in r5r 2.5.0 either, and in the
  fares analysis of [Porto Alegre](example-scenarios.md), on 103 origins,
  r5r 2.5.0 gives the same access as peabiru, origin by origin, with the
  fare structure and without it.

Besides the functions it shares with r5r, peabiru has functions of its own,
which r5r has not: [`trip_options()`](trip-options.md), and
[`locate_facilities()` and `floating_catchment()`](facility-location.md).

## Moving a script from r5r

Calls translate one to one; the R types become Python types, and r5r's
`r5r_network` argument is called `network`.

| r5r (R) | peabiru (Python) |
|---|---|
| `r5r_network <- build_network(path)` | `network = peabiru.build_network(path)` |
| `travel_time_matrix(r5r_network, origins, destinations, ...)` | `peabiru.travel_time_matrix(network, origins, destinations, ...)` |
| `travel_time_matrix(r5r_network = net, ...)` | `peabiru.travel_time_matrix(network=net, ...)` |
| `setup_r5()`, `stop_r5()`, `download_r5()`, `r5r_cache()`, `r5r_sitrep()`, `options(java.parameters = ...)` | nothing: there is no Java to set up, stop or give memory to |
| `data.frame` / `sf` POINT with `id`, `lon`, `lat` | `pandas.DataFrame` with `id`, `lon`, `lat` / `geopandas.GeoDataFrame` of points |
| `mode = c("WALK", "TRANSIT")` | `mode=["WALK", "TRANSIT"]` (or a string) |
| `departure_datetime = as.POSIXct("2019-05-13 14:00:00", tz = "America/Sao_Paulo")` | `departure_datetime=datetime.datetime(2019, 5, 13, 14, 0)` (naive or aware) |
| `max_walk_time = Inf`, `n_threads = Inf` | `max_walk_time=math.inf`, `n_threads=math.inf` (the default; `None` means the same) |
| `NULL` (`seed`, `cutoffs`, `decay_value`, ...) | `None` |
| `c(0, 15, 30)` (`cutoffs`, `percentiles`, ...) | a list or tuple, `[0, 15, 30]` |
| result `data.table` / `sf` | result `pandas.DataFrame` / `geopandas.GeoDataFrame` |
| `integer` columns with `NA` (`travel_time_pXX`, `n_rides`, `travel_time`) | nullable `Int32` with `<NA>` |
| `integer` columns without `NA` (`percentile`, `cutoff`, `draw_number`, `option`, `segment`, ...) | `int32` |
| `double` columns (`accessibility`, times of expanded matrices, ...) | `float64`, `NaN` where r5r has `NA` |
| `double` OpenStreetMap ids (`osm_id` of `street_network_to_sf()` and line isochrones) | `int64` (R has no 64-bit integers) |
| `character` columns (`from_id`, `to_id`, `id`, `opportunity`, `departure_time`, `routes`, ...) | object dtype holding `str`; a missing value is `None` |
| `logical` columns (`found`, `walk`, `car`, ...) | `bool` |
| `Date` column of `check_transit_availability()` | `datetime64` |
| a fare structure (a `list` of settings and `data.table`s) | a `dict` with the same keys, and `pandas.DataFrame` tables |
| `street_network_bbox(output = "bbox")` / `"vector"` / `"polygon"` | a tuple `(xmin, ymin, xmax, ymax)` / a dict with those keys / a `GeoSeries` |

For example, this r5r call

```r
ttm <- travel_time_matrix(
  r5r_network, points, points,
  mode = c("WALK", "TRANSIT"),
  departure_datetime = as.POSIXct("2019-05-13 14:00:00", tz = "America/Sao_Paulo"),
  percentiles = c(25, 75),
  max_walk_time = 15,
  seed = 42
)
```

is, in peabiru:

```python
import datetime as dt
import peabiru

network = peabiru.build_network(peabiru.sample_data_path(), n_threads=2)
points = peabiru.sample_points()
ttm = peabiru.travel_time_matrix(
    network, points, points,
    mode=["WALK", "TRANSIT"],
    departure_datetime=dt.datetime(2019, 5, 13, 14, 0),
    percentiles=[25, 75],
    max_walk_time=15,
    seed=42,
    n_threads=2,
)
print(ttm.dtypes)
```

```text
from_id            object
to_id              object
travel_time_p25     Int32
travel_time_p75     Int32
dtype: object
```

## Differences

### General

<!-- diff:no-java -->
- **No Java.** There is no JVM, no `java.parameters` and no R5 jar. r5r's
  five functions that manage Java (`setup_r5()`, `stop_r5()`,
  `download_r5()`, `r5r_cache()`, `r5r_sitrep()`) do not exist in peabiru:
  there is nothing to manage.

<!-- diff:deprecated-args -->
- **Argument names.** r5r's `r5r_network` is `network` in peabiru. r5r's
  deprecated arguments do not exist: `r5r_core` (its old name for the
  network argument) and `isochrone(sample_size=...)`.

<!-- diff:result-type -->
- **Results are pandas objects**: `pandas.DataFrame`s, and
  `geopandas.GeoDataFrame`s where r5r returns `sf` objects (also the tables
  of a fare structure and the edges, vertices, stops and routes of the
  network). Column names, order and values are the same; the types are the
  Python equivalents in the table above.

<!-- diff:sf-any-crs -->
- **Geometries in another coordinate reference system** (R only). The R
  package of peabiru reprojects an `sf` input in any CRS to WGS 84, with a
  message, where r5r stops with an error. In Python, as in r5r, a
  `GeoDataFrame` of points or of scenario polygons or lines must be in
  EPSG:4326 (a `ValueError` otherwise): reproject it with
  `GeoDataFrame.to_crs(4326)`.

<!-- diff:network-in-memory -->
- **The network lives in memory, and is saved only when asked.** By
  default nothing is written to the data directory (r5r writes
  `network.dat` and `gtfs_errors.csv` there), and `build_network()` always
  builds anew. With `cache=True` the network is kept in the file
  `peabiru.network` of the data directory and read from there next time,
  while the `.pbf`, the GTFS feeds and the raster have the same names,
  sizes and modification times and the options are the same;
  `overwrite=True` then builds it again, as r5r's does.
  [`save_network()`][peabiru.save_network] writes a network to a file of
  your choice and [`load_network()`][peabiru.load_network] reads it back
  in a later session; a [`Network`][peabiru.Network] can also be pickled,
  and so be sent to other processes. `temp_dir` is accepted and checked,
  and has no effect, and so has `overwrite` without `cache`.

<!-- diff:n-threads-build -->
- **`build_network()` takes `n_threads`**, the threads used to read the
  `.pbf`, `car_hierarchy`, which prepares the car trips of
  [`detailed_itineraries()`][peabiru.detailed_itineraries],
  [`trip_options()`][peabiru.trip_options] and
  [`driving_directions()`][peabiru.driving_directions] for networks as large
  as a country, `car_only`, which keeps only the streets a car may use,
  `road_features`, which records the tolls, ferries and unpaved streets for
  `avoid` of `detailed_itineraries()` and `driving_directions()`,
  `surface_speeds`, which slows cars down by the surface of the streets, and
  `street_names`, which keeps the names of the streets for
  [`street_edges()`][peabiru.street_edges],
  [`driving_directions()`][peabiru.driving_directions] and the directions of
  [`match_trace()`][peabiru.match_trace]. With `road_features` cars may also
  take the ferries.

<!-- diff:verbose-progress -->
- **`verbose` and `progress`** are checked, but peabiru prints no progress
  counter; `verbose=True` only reports the build of the network, on
  standard error.

<!-- diff:error-classes -->
- **Errors are Python exceptions**, with messages of peabiru's own. The
  checks of the arguments are the same as r5r's, and most messages read as
  r5r's (checkmate's and cli's wording) in Python's terms: `None` for
  `NULL`, `bool`, `str`, `float`, `int` and `datetime` for R's types,
  positions counted from 1 as in R, cli's bullets and line breaks dropped,
  `network` and `peabiru.Network` where the network is named. Some are
  worded differently: r5r turns numbers and logical values given as a mode
  (`mode`, `mode_egress`, `by`) into text and reports the text as not a
  mode, where Python reports the value's type; `arrival_datetime` is
  checked itself (r5r checks the departure,
  `arrival_datetime - max_trip_duration`); `all_to_all` is named as such
  (r5r names the internal `unique_ids`); and a missing `fare_cutoffs` is
  the default. The repository checks the 1,367 cases shared by the three
  packages (`bench/compare/argument_errors.json`): 1,215 read the same in
  Python, and 152 are the ones worded differently.
  Classes: `TypeError` for an argument of the wrong type,
  `ValueError` for an invalid value, `RuntimeError` for a file that cannot
  be read or a network that cannot be built, and
  [`peabiru.UnsupportedError`][peabiru.UnsupportedError] (a
  `NotImplementedError`) for the refusals listed below. Warnings (ids that
  are not strings, missing coordinates, missing opportunity counts, few
  services running on the date, ...) are `UserWarning`s.

### Where peabiru is deterministic and r5r is not

<!-- diff:gtfs-errors-order -->
- **[`get_gtfs_errors()`][peabiru.get_gtfs_errors] reads the feeds again**
  (r5r reads the `gtfs_errors.csv` its `build_network()` wrote) and lists the
  rows feed by feed in the order gtfs-lib finds them; r5r's order is that of
  a Java `HashSet` and changes from run to run. The rows and columns are the
  same.

<!-- diff:elevation-strictmath -->
- **Elevation rasters in a projected system.** In a raster that is not in
  EPSG:4326, r5r reads one pixel or the other for a street point within
  nanometres (5e-8 m, or 2e-13 degrees) of a pixel boundary or of the
  raster's edge, depending on the last bits of the JVM's sines and cosines;
  peabiru reads the pixel Java's `StrictMath` gives, on every machine, and
  warns once with the number of such points (see
  [Elevation](elevation.md)).

<!-- diff:street-expanded -->
- **Expanded and arrival matrices need public transport.** With a street
  mode alone, r5r reports the same trip for every minute of a departure time
  taken from the computer's clock, not from `departure_datetime`; peabiru
  raises `UnsupportedError` there (use
  [`travel_time_matrix()`][peabiru.travel_time_matrix] for street modes).

<!-- diff:itineraries-frequency -->
- **[`detailed_itineraries()`][peabiru.detailed_itineraries] on a
  frequency-based feed.** r5r refuses public transport itineraries on a
  network whose GTFS has a `frequencies` table (it asks for the feed to be
  converted with `gtfstools::frequencies_to_stop_times()`), because the
  departures of a Monte Carlo draw are not trips that run. peabiru routes
  them with expected waits and no draws: a frequency-based vehicle is
  boarded a minute plus half the headway after the traveller reaches the
  stop, the result has a column `expected_wait` that marks those rides,
  the call warns once
  ([`ExpectedWaitWarning`][peabiru.ExpectedWaitWarning]), and the result is
  the same on every run. `suboptimal_minutes` must be 0 there. See
  [Detailed itineraries](itineraries.md#frequency-based-trips). On a
  network of timetables the itineraries are r5r's, but for the walk off
  the street at the end of a direct trip (next item).

<!-- diff:itineraries-off-street -->
- **The walk off the street at the end of a direct trip.** A point away
  from the streets is reached on foot, at `walk_speed` whatever the mode,
  from where it meets the nearest street. r5r's travel-time matrices count
  that walk at both ends of a trip; its detailed itineraries count it at
  the origin only when the trip goes by a street mode alone (`WALK`,
  `BICYCLE` or `CAR`, and the direct trip among public transport
  itineraries). On r5r's Porto Alegre sample a pair of points 992 m and
  1,424 m from the streets is 57 minutes apart on foot in the matrix, both
  ways, and 33.4 and 40.6 minutes in the itineraries; and a public
  transport itinerary can take the direct walk over a ride whose last leg
  counts the walk.
  [`detailed_itineraries()`][peabiru.detailed_itineraries] counts the walk
  at both ends: `segment_duration`, `total_duration`, `distance` and
  `total_distance` of a direct trip include the walk from the origin to
  the street and from the street to the destination, so that on foot the
  itinerary takes the time of
  [`travel_time_matrix()`][peabiru.travel_time_matrix] (within a second;
  the matrix rounds down to whole minutes), and the direct option of
  [`trip_options()`][peabiru.trip_options] is timed the same way. The
  `distance` of the first leg of a public transport trip includes the walk
  from the origin to the street (its duration already did, as in r5r; the
  last leg's line ends at the destination itself). The lines are r5r's:
  they run along the streets. For a pair whose two points meet the same
  street segment, see "Two points on the same street segment" below.

Not a difference: in the functions that draw departures (the matrices,
accessibility, isochrones and the Pareto frontier), without `seed`,
frequency-based GTFS feeds give random results in both packages; with a
`seed`, the draws are the same.

### Where peabiru routes differently on purpose

<!-- diff:fares-frequency -->
- **Fares on a network with frequency-based trips.** With a fare
  structure, r5r's `travel_time_matrix()`, `accessibility()` and
  `pareto_frontier()` board a trip of `frequencies.txt` only in the last
  period it has in the day (a later period, or a later trip of the same
  pattern, overrides an earlier one), so that before that period those
  trips are not ridden: the travel times are those of the timetabled
  trips, or of the street mode alone on a feed that is all frequencies,
  and r5r says nothing. peabiru boards every trip at its first vehicle
  after the traveller is ready, in whichever period that falls, as it
  does without fares. On such networks the results with fares differ
  from r5r's (on the São Paulo sample at 14:00, 270 of 729 pairs are
  faster than on foot with fares, 272 without, where r5r gives the
  walking times); on a network of timetables they are r5r's. See
  [Fares](fares.md#frequency-based-trips).

<!-- diff:itineraries-car-fastest -->
- **The route of a trip by car.** r5r's `detailed_itineraries()` searches
  for a trip by car toward the destination with an estimate of the time left
  that takes the car at 8 km/h, far below the speed of the streets, so the
  search is not exact: for most pairs it returns a slower, often longer
  route than the fastest one, slower than its own `travel_time_matrix()`. On
  r5r's Porto Alegre sample (95 points, 8,742 pairs), its car itineraries
  take a median of 4.5 minutes more than the matrix (11.8 at the 90th
  percentile, up to 31.9), and a pair the matrix reaches within
  `max_trip_duration` may have no car itinerary. peabiru's trip by car (in
  [`detailed_itineraries()`][peabiru.detailed_itineraries], alone or as the
  direct trip with `mode=["CAR", "TRANSIT"]`, and the direct option of
  [`trip_options()`][peabiru.trip_options]) takes the fastest route: its
  time is the matrix's to the second (the matrix counts the turn from the
  last street onto the destination's street segment too: see the next item),
  and less than a minute more in the result, as the matrix rounds down to
  whole minutes. Of those pairs, 846 keep r5r's time (within 9 seconds) and
  7,896 are faster, by a median of 4.3 minutes and up to 31.5: their
  durations, distances, lines and `osm_id_list` differ from r5r's. With
  `shortest_path=True` and public transport, the faster car trip may replace
  r5r's public transport trip. Inside a turn restriction, two ways of
  reaching a street are compared by their time, where r5r keeps the first to
  arrive (and so does its matrix); peabiru's matrix compares them by time
  too (see "Travel times by car through turn restrictions" below), so the
  itinerary is never faster than the matrix. The trips on foot and by
  bicycle are r5r's (but for the last two items of this section); the legs by car
  to and from public transport (`mode_egress="CAR"`, car access) take r5r's
  routes, timed to the destination as in the next item.

<!-- diff:car-turn-at-destination -->
- **Travel times by car to a point.** r5r times the last stretch of a trip
  by car, from the street corner to the point's place on its street segment,
  by adding that part of the segment to the earliest time at either end of
  the segment: without the turn from the street the car arrives by onto the
  segment, and at the speed of the segment's forward direction both ways.
  peabiru counts that turn (0, 10, 30 or 90 seconds; a turn restriction that
  forbids it is kept) and the speed of the direction driven, as its trip by
  car in `detailed_itineraries()` does. Travel times by car are therefore
  r5r's or longer, by up to 90 seconds before the rounding to whole minutes
  (in a handful of pairs a minute shorter, where the direction driven is
  faster than the forward one): in
  [`travel_time_matrix()`][peabiru.travel_time_matrix],
  `expanded_travel_time_matrix()`, `arrival_travel_time_matrix()`,
  `accessibility()`, `isochrone()` and `pareto_frontier()` with
  `mode="CAR"`, in the direct trip by car with `mode=["CAR", "TRANSIT"]`,
  and in the legs by car from public transport to the destination
  (`mode_egress="CAR"`). The times to the stops of a car access do not
  change for this reason (stops are at street vertices; but see the next
  item). On r5r's Porto Alegre sample (1,227 points, 1,483,605 pairs, 120
  minutes at most), 270,072 pairs take one minute more than in r5r, 2 take
  two more and 5 one less; on the São Paulo sample (323 points), 19,893 of
  104,329 pairs take one minute more and 135 two more. Walking times are r5r's (for cycling
  times see the item on the parts of the end street segments below).

<!-- diff:car-fastest-in-restrictions -->
- **Travel times by car through turn restrictions.** A turn restriction
  forbids (or requires) a turn at the end of a street, or of a sequence of
  streets. A car search keeps apart the ways of reaching a street that are
  in the middle of such a restriction, since they may not turn where others
  may; of the ways with the same progress through the same restrictions, r5r
  keeps the first to reach the street, even when a later one is faster.
  peabiru keeps the fastest, so its travel times by car are the fastest
  times the network allows, and its trips by car in `detailed_itineraries()`
  take them to the second (but for the rounding of the part of the last
  segment). Times can only be shorter than by r5r's rule, in
  `travel_time_matrix()`, `expanded_travel_time_matrix()`,
  `arrival_travel_time_matrix()`, `accessibility()`, `isochrone()` and
  `pareto_frontier()` by car, the direct trip by car with `mode=["CAR",
  "TRANSIT"]`, the legs by car from public transport to the destination
  (`mode_egress="CAR"`) and the times to the stops of a car access. Only
  networks with turn restrictions change; r5r's Porto Alegre and São Paulo
  samples have none. On the city of Porto Alegre (1,354 turn restrictions,
  1,536 points of a 700 m grid, 1,601,519 pairs within 120 minutes), 12,943
  pairs take a minute less than by r5r's rule and none more. Against r5r
  2.5.0, on the streets without GTFS feeds and with the previous item: 7,812
  pairs take one minute less, 1,334,243 the same, 257,598 one more, 1,313
  two more, and 553 three to five more (where a turn restriction forbids the
  turn onto the destination's street segment, and the car goes round).

<!-- diff:car-restrictions-on-cut-streets -->
- **Turn restrictions on streets that are cut.** In r5r a turn restriction
  does not survive the cutting of its streets. A transit stop that is not at
  a corner cuts the street segment it is on in two, and so does a
  park-and-ride, and the restrictions stay on the first half, where the turn
  cannot be made. A forbidden turn is then allowed, and a mandatory one can
  close the street to cars. Of a via way that other streets cut in several
  segments, r5r keeps the last one alone, with the same effect. peabiru
  writes the restrictions anew when a street is cut, also by the stops a
  scenario adds, and keeps all the segments of a via way, so that they
  always mean the turns they mean in OpenStreetMap; a relation whose ways do
  not go on from one another is left out. Travel times by car change, in
  both directions, in every function that has them (by car alone, in the
  access by car to public transport and in the egress from it), and only on
  networks with turn restrictions; those on foot, by bicycle and by public
  transport with them do not. On the city of Porto Alegre (1,354 turn
  restrictions, 1,536 points of a 700 m grid) with its two GTFS feeds, 132
  restrictions lost their turn in this way, and of the 1,601,474 pairs r5r
  has within 120 minutes by car 1,049,612 take the same time as in r5r
  2.5.0, 143,948 one minute less, 197,392 two to fourteen less and 210,522
  one or more longer (by the previous items). Without the feeds 57
  restrictions were lost, and keeping them makes 865 pairs take a minute
  more.

<!-- diff:linking-at-far-longitudes -->
- **Points far from Greenwich and from the equator.** r5r places a point on
  its street with longitudes divided by the cosine of the latitude, in
  numbers that have no room for the result where the degrees of longitude
  are more than 214.7 times that cosine: in New Zealand but for the far
  north, in most of Alaska, in the north-west of Canada, in the east of
  Siberia and in the far north of Greenland. There every longitude becomes
  the same, and points are put elsewhere along their street, or on another
  one. peabiru puts them where they are. In a made-up town at the
  coordinates of Wellington, 330 of 400 points move by more than a metre, by
  up to 127, and 20% of the walking times, 6% of those by bicycle and 4% of
  those by car by more than 30 seconds. Transit stops and park-and-rides are
  linked by the same rule. Everywhere else the places are r5r's.

<!-- diff:bicycle-closed-directions -->
- **Directions closed to bicycles.** OpenStreetMap closes a direction of a
  street to bicycles with `bicycle:forward` or `bicycle:backward` and a
  value such as `no` or `use_sidepath`. r5r takes such a street for one-way
  in the other direction. This opens a one-way street to bicycles against
  the traffic, where only the direction of the traffic was closed, and when
  both directions are closed it leaves the forward one open. In peabiru each
  tag closes its own direction, whatever the other tags of the street say,
  and never opens the other. Bicycle times become longer, and only near
  these streets: of the streets of OpenStreetMap about 480 one-way ones have
  the direction of the traffic closed, and about 200 both directions
  (January 2027). In Helsinki one street changes, and 1 of 336,727 pairs of
  points takes a minute more; on the city of Porto Alegre and on r5r's
  samples none does.

<!-- diff:bicycle-end-parts -->
- **The parts of the street segments at the two ends of a bicycle trip.** A
  point meets the streets on a street segment (the street between two
  intersections), and a trip by bicycle starts and ends on the part of that
  segment between the point and the segment's ends. r5r rides the parts at
  the origin at `bike_speed` whatever the segment allows, and times the part
  at the destination by the mode its search arrives with at the end of the
  segment. peabiru times each part as that direction of the segment lets a
  cyclist travel it: ridden at `bike_speed` where cycling is allowed at
  `max_lts`; walked at `walk_speed` where it is not (a street above
  `max_lts`, or one that forbids cycling that way) and walking is allowed;
  ridden where neither is. Between two points on the same segment, a
  direction ridden goes straight along it, as before; a direction walked is
  compared with the trip round the segment's ends, and the faster is taken.
  The bicycle trip of
  [`detailed_itineraries()`][peabiru.detailed_itineraries] (and the direct
  option of [`trip_options()`][peabiru.trip_options]) times those parts
  alike, so it takes the matrix's seconds, where r5r's itineraries were up
  to 25.9 minutes slower than its matrix on the city of Porto Alegre.
  Bicycle times are therefore r5r's where neither point meets a segment
  walked in either direction, and always with `max_lts=4` (a point links by
  bicycle only to a segment cyclists may ride both ways); otherwise they are
  longer, by at most the walk of the walked parts less their ride. This
  holds for [`travel_time_matrix()`][peabiru.travel_time_matrix],
  `expanded_travel_time_matrix()`, `arrival_travel_time_matrix()`,
  `isochrone()` and [`detailed_itineraries()`][peabiru.detailed_itineraries]
  by bicycle (and `accessibility()`, which is r5r's or lower), for the
  direct trip by bicycle with `mode=["BICYCLE", "TRANSIT"]` and for the
  bicycle access to the stops; the bicycle leg from public transport to the
  destination (`mode_egress="BICYCLE"`) does not change (it is timed from a
  table of distances, which does not look at the level of traffic stress).
  The parts have no slope cost, as before. On r5r's Porto Alegre sample
  (1,227 points, `max_lts=2`, 120 minutes at most), 504,259 of 1,452,296
  pairs take longer (275,505 by one minute, 124,999 by two, 103,755 by three
  or more, up to 16) and 3,158 go beyond 120 minutes; on the São Paulo
  sample (323 points), 40,302 of 104,329 pairs take longer (25,028 by one
  minute, up to 7). With a logistic decay at 30 minutes, accessibility by
  bicycle falls by 3.1% (Porto Alegre) and 2.7% (São Paulo) in total.
  Walking and driving do not change.

<!-- diff:itineraries-same-segment -->
- **Two points on the same street segment.** When the origin and the
  destination meet the same street segment (the street between two
  intersections), r5r's travel-time matrices go straight along the segment,
  but its detailed itineraries reach the destination only from one of the
  segment's two ends: the trip goes to a corner and comes back. On r5r's
  Porto Alegre sample, of 2,454 pairs of points 10 to 250 m apart, 414
  walking itineraries, 358 by bicycle and 729 by car take that detour, 2.0,
  1.0 and 2.1 minutes slower than the matrix at the median (up to 16.6, 4.7
  and 6.2). peabiru's direct trip (in
  [`detailed_itineraries()`][peabiru.detailed_itineraries], alone or as the
  direct trip among public transport itineraries, and the direct option of
  [`trip_options()`][peabiru.trip_options]) goes straight along the segment
  when the mode may travel it in that direction and that is faster than the
  detour. On foot it then takes the time of
  [`travel_time_matrix()`][peabiru.travel_time_matrix] (the same seconds;
  its minutes are the matrix's to one minute up, since the matrix rounds
  down), and so does a car where the segment has the same speed both ways; a
  one-way street is driven in its direction only (as in r5r, a car point
  links only to a street it may drive both ways). A bicycle rides along the
  segment where it may ride it (its permissions and `max_lts`) and is walked
  at `walk_speed` where it may not but walking is allowed, and takes the
  matrix's time, which times that stretch the same way (see the previous
  item); where walking along is slower than riding round the segment's ends,
  the trip goes round, as the matrix does. The line of such a trip is the
  piece of the segment between where the two points meet it, `osm_id_list`
  and `edge_id_list` the segment's way and edge, and `distance` that piece
  plus the walks off the street. The same point as origin and destination is
  a trip of no length along the street (the walks off the street there and
  back), where r5r's goes to a corner and back. Every other pair is r5r's.

### Warnings peabiru adds

<!-- diff:elevation-wrapped -->
- **Voids and out-of-range elevations.** Voids and values beyond
  +/-3276.7 m are stored wrapped around in both packages (R5 keeps
  decimetres in 16-bit integers: SRTM's -32768 voids become 0 m, -9999
  becomes 3108.2 m, and a NaN no-data value is stored as 0 m), so the slope
  costs are the same; peabiru warns, counting them and the samples equal to
  the raster's no-data value. r5r is silent. (The `StrictMath` item above
  also warns.) r5r warns on every call with a scenario that walking and
  cycling may be affected by missing elevation; peabiru warns, in its own
  words, only on a network with elevation.

### Errors where r5r fails later or routes on corrupted values

<!-- diff:errors-instead-of-failures -->
- **Clear errors instead of failures.** peabiru raises an error of its own,
  saying what is wrong, where r5r lets a value through and then fails in
  Java or with an internal R error: an empty `percentiles`; a missing
  destination id, or any missing id with `output_dir` (Java's
  `NullPointerException`); an `arrival_datetime` that is not a `datetime`;
  an isochrone `polygon_output` that is not a boolean, or a fractional
  `zoom` (r5r passes it to R5); origins without rows in `isochrone()`; a
  `carspeed_scale` of NaN; an `osm_id`, `max_speed` or `lts` of a scenario
  table that Java cannot parse (`NumberFormatException`); a zero-length
  `radius` in `find_snap()`; a fare structure with a column r5r does not
  know, whose fare type is not in `fares_per_type` or that misses a route
  of the network (Java's `NullPointerException`);
  `write_fare_structure()` on a structure that is not one;
  `get_gtfs_errors()` on a folder that does not exist.

<!-- diff:scenario-wrap -->
- **Scenarios R5 would corrupt.** Scenarios whose car speeds R5's 16-bit
  cm/s would wrap or bring to 0 or less (a negative factor or speed in
  `new_carspeeds`, a polygon `scale` of `math.inf` or 0, a `carspeed_scale`
  far above 1) and a `carspeed_scale` beyond the 32-bit float range are
  errors; r5r routes on the wrapped speeds, hands R5 Infinity, or fails
  dividing by zero. Polygons that are not valid, and ties between polygons
  that peabiru cannot settle exactly as R5 does, are errors too (see
  [Scenarios](scenarios.md)).

### Refusals

r5r accepts these; peabiru stops with an error that says so, never
ignoring the request:

<!-- diff:refuse-fare-calculators -->
- R5's own fare calculators (a fare structure with a `type`):
  `UnsupportedError`.

<!-- diff:refuse-elevation-formats -->
- An elevation raster that is not a one-band GeoTIFF, north up,
  uncompressed or compressed with LZW, Deflate or PackBits, in EPSG:4326 or
  in a system whose GeoTools transform peabiru reproduces (SIRGAS 2000 4674,
  SAD69 4618, Corrego Alegre 4225 and their UTM zones used in Brazil,
  SIRGAS 2000 / Brazil Polyconic 5880, WGS 84 / UTM 32601-32660 and
  32701-32760, Pseudo-Mercator 3857) given by its EPSG code; a `.prj` file
  next to the raster (r5r uses its system instead of the GeoTIFF's); a
  raster named `.tiff` (r5r fails on it); more than one raster in the data
  directory (r5r reads the last one listed); a street point that
  `StrictMath` puts on a projected raster's outer edge (r5r fails there
  too). These are `RuntimeError`s from `build_network()`.

<!-- diff:refuse-multiple-pbf -->
- More than one `.pbf` file in the data directory (r5r uses one of them):
  `ValueError`.

<!-- diff:output-dir-ids -->
- **Ids that cannot name a file, with `output_dir`.** The files are named
  after the ids (`from_<id>.csv`), so an id holding a path separator (`/` or
  `\`) or NUL, and on Windows also `< > : " | ? *`, raises `ValueError`
  naming the id, before anything is routed or written. r5r fails on such an
  id with Java's `FileNotFoundException` (`a/b`, `../x`) or writes a file of
  another name (`from_a\b.csv` on Linux and macOS).
  [`trip_options()`][peabiru.trip_options] follows the same rule;
  [`detailed_itineraries()`][peabiru.detailed_itineraries] keeps the check
  r5r makes.

<!-- diff:refuse-pareto-output-dir -->
- [`pareto_frontier()`][peabiru.pareto_frontier] with `output_dir` (r5r
  writes CSV files): `UnsupportedError`.

<!-- diff:car-egress-history -->
- [`detailed_itineraries()`][peabiru.detailed_itineraries] with
  `mode_egress="CAR"`: where a car search crosses a turn restriction with two
  or more via ways, r5r's itineraries can depend on the searches that ran
  before (R5 reverses those via edges in place); peabiru returns what r5r
  gives on a freshly built network for that pair alone with one thread, with
  a warning naming the pairs some other order would change (see
  [Detailed itineraries](itineraries.md#car-egress-and-turn-restrictions)).
  In r5r a car matrix, accessibility or Pareto frontier computed after such
  a call could differ too (none did on Porto Alegre); peabiru's are those of
  a fresh network.

(The expanded and arrival matrices by a street mode alone, above, are also
a refusal.)

### Output details

<!-- diff:write-fare-zip -->
- [`write_fare_structure()`][peabiru.write_fare_structure] writes the same
  CSV files as r5r, deflated in the same order, but the archive's bytes
  differ from r5r's (which also holds file dates); each package reads the
  other's files. As in r5r 2.5.0, `debug_path` and `debug_info` are kept in
  the structure and no debug file is written.

<!-- diff:isochrone-make-valid -->
- [`isochrone()`][peabiru.isochrone] returns the polygons r5r hands to
  `sf::st_make_valid()`, vertex for vertex on the same platform, without
  that last s2 rebuild: they cover the same areas but are not snapped to
  1e-7 degrees and are always `MultiPolygon`s. Pass them to
  `shapely.make_valid()` if your tools need valid geometries. Line
  isochrones route to the centroids r5r takes with `sf::st_centroid()`, to
  within about 1e-14 degrees.

<!-- diff:platform-order -->
- Not a difference, but worth knowing: GTFS feeds are loaded in the order
  in which the operating system lists the directory, as R5 loads them, so
  with more than one feed the expanded and arrival matrices can differ
  slightly between macOS and Linux (another stop or route for a few trips),
  exactly as r5r's do; isochrone rings follow the C++ library isoband is
  built with (libc++ on macOS, libstdc++ on Linux and Windows), as r5r's.

### Only in Python

- **Required arguments after optional ones** have a default of `None`
  (Python cannot have a required argument after optional ones):
  `arrival_datetime` of
  [`arrival_travel_time_matrix()`][peabiru.arrival_travel_time_matrix], and
  `fare_structure` and `fare_cutoffs` of
  [`pareto_frontier()`][peabiru.pareto_frontier]. Leaving them out is an
  error, as in r5r.
- **Ids** that are not strings are converted with `str()`, with a warning,
  as r5r converts them. For integer ids this is what R's `as.character()`
  gives; for floating-point ids the text can differ (`str(1.0)` is `"1.0"`,
  R gives `"1"`).
- **Naive datetimes** are read as clock times. For
  `arrival_travel_time_matrix()`, `arrival_datetime - max_trip_duration` is
  then computed on the clock time; an aware datetime gets R's `POSIXct`
  arithmetic on the absolute time (which matters only across a
  daylight-saving change).
- **A route of [`transit_network_to_sf()`][peabiru.transit_network_to_sf]
  whose line has a single point** (a pattern with one linked stop) is a
  shapely `Point`; r5r's `sf` holds a one-point `LINESTRING`, which shapely
  cannot represent.

### The same on purpose

Some behaviours that may surprise are R5's or r5r's, and peabiru has them
too, so that the results are equal:

- walking trips are routed from the destinations when there are more
  origins than destinations (and no elevation raster), and the columns
  swapped back;
- the Monte Carlo draws of frequency-based feeds come from R5's random
  number generator (a Mersenne Twister seeded from `seed` and the origin's
  coordinates), so the same `seed` gives the same numbers;
- accessibility uses the `FastMath.exp()` of Apache Commons Math that R5
  calls, which makes the values bit-identical;
- departure times past midnight are written past `24:00:00`, as R5 writes
  them, and the expanded and arrival matrices accept at most 5,000
  destinations, R5's limit;
- `max_lts` defaults to 2 and `max_rides` to 3;
- `CAR_PARK` and `BICYCLE_RENT` are rejected;
- [`build_network()`][peabiru.build_network] refuses a GTFS feed with
  errors of priority `HIGH`;
- [`detailed_itineraries()`][peabiru.detailed_itineraries], on a network
  of timetables, numbers the options in the same order, and gives the same
  OpenStreetMap ids with `osm_link_ids=True`;
- with fares, exactly 200 Monte Carlo draws, or too many for the window,
  are errors (r5r issue 602);
- a call with a scenario routes without slope costs (r5r issue 555).

## From r5py

r5py has an API of its own. The main correspondences, with r5py's names as
of r5py 1.1.7:

| r5py | peabiru |
|---|---|
| `TransportNetwork(osm_pbf, gtfs=[...])` or `TransportNetwork.from_directory(path)` | `build_network(directory)`, a directory with one `.pbf` and the GTFS `.zip` files |
| `TravelTimeMatrix(network, origins=..., destinations=..., ...)` | `travel_time_matrix(network, origins, destinations, ...)` |
| origins as a `GeoDataFrame` with `id` and point geometry | a `DataFrame` with `id`, `lon`, `lat`, or the same `GeoDataFrame` |
| `transport_modes=[TransportMode.TRANSIT, TransportMode.WALK]` | `mode=["WALK", "TRANSIT"]` |
| `departure=datetime(...)` | `departure_datetime=datetime(...)` |
| `departure_time_window=timedelta(minutes=10)` | `time_window=10` (minutes) |
| `max_time=timedelta(hours=2)` | `max_trip_duration=120` (minutes) |
| `max_time_walking=timedelta(...)` | `max_walk_time=...` (minutes) |
| `speed_walking=3.6`, `speed_cycling=12.0` | `walk_speed=3.6`, `bike_speed=12` |
| `max_bicycle_traffic_stress` (default 3) | `max_lts` (default 2) |
| `max_public_transport_rides` (default 8) | `max_rides` (default 3) |
| result column `travel_time` (with the default `percentiles=[50]`) | `travel_time_p50` (always one column per percentile) |
| `TransportNetwork(..., elevation_model="dem.tif", elevation_cost_function=ElevationCostFunction.TOBLER)` | a `.tif` raster in the directory and `build_network(directory, elevation="TOBLER")` (see [Elevation](elevation.md)) |
| `DetailedItineraries(network, origins, destinations, force_all_to_all=True, ...)` | `detailed_itineraries(network, origins, destinations, all_to_all=True, ...)` |
| `Isochrones(network, origins, isochrones=[timedelta(minutes=15), ...], ...)` | `isochrone(network, origins, cutoffs=[15, ...], ...)` (minutes) |

Results are equal to r5py's only where r5py runs the same R5 version with
the same parameters; peabiru is compared with r5r, not with r5py.

## References

Pereira, R. H. M., Saraiva, M., Herszenhut, D., Braga, C. K. V., and
Conway, M. W. (2021). r5r: Rapid Realistic Routing on Multimodal Transport
Networks with R5 in R. *Findings*, 21262.
[doi:10.32866/001c.21262](https://doi.org/10.32866/001c.21262)

Conway, M. W., Byrd, A., and van der Linden, M. (2017). Evidence-Based
Transit and Land Use Sketch Planning Using Interactive Accessibility
Methods on Combined Schedule and Headway-Based Networks. *Transportation
Research Record*, 2653(1), 45-53.
[doi:10.3141/2653-06](https://doi.org/10.3141/2653-06)
