# Compared with r5r

[r5r](https://github.com/ipea/r5r) is the R package of Ipea that runs
Conveyal's R5 routing engine on a Java virtual machine. This page is for
those who know it: what peabiru shares with r5r, what differs, and how to
move a script over. It compares the JavaScript package with r5r 2.5.0
(R5 7.6).

## What is shared

- **The routing model is R5's.** peabiru's engine is a port of R5 to Rust:
  the same street network built from OpenStreetMap, the same linking of
  stops and points, the same public transport search with percentiles and
  Monte Carlo draws, the same fare rules, slope costs and scenarios.
- **The fine print of the model is R5's too.** Details that other pages
  state as plain facts about peabiru come from it: the multi-criteria
  router (McRAPTOR) used with fares and for alternative itineraries; the
  fare rules (R5's rule-based in-routing fare calculator), with fares read
  as 32-bit floats; the levels of traffic stress; elevations in 16-bit
  decimetres and car speeds in 16-bit centimetres per second; the limit of
  5,000 destinations for the expanded and arrival matrices; how the lines
  of itineraries are drawn; the exponential of the decay functions (Apache
  Commons Math's `FastMath.exp`, which R5 calls); the transforms of
  projected elevation rasters (those of GeoTools, with the sines and
  cosines of Java's `StrictMath`); and the checks of the GTFS feeds (those
  of gtfs-lib, R5's GTFS library).
- **The results are the same.** The repository compares peabiru with r5r
  on its test networks (Porto Alegre and São Paulo, and the whole city of
  Porto Alegre) on every push: travel-time matrices, accessibility,
  expanded and arrival matrices, isochrones, detailed itineraries, fares
  and Pareto frontiers come out identical, row for row and value for
  value, with the exceptions listed below. The JavaScript package is
  compared cell by cell with peabiru's native tool
  (`bench/compare/js_parity.mjs`). With frequency-based feeds the results
  are random without a `seed`, in both; with the same `seed` they are
  equal.
- **The functions have the same shape**: one function per kind of result,
  with the same arguments (here options in camelCase), defaults and result
  columns.

`tripOptions()` (see [Trip options](trip-options.md)) is peabiru's own
planner and has no counterpart in r5r; neither have `locateFacilities()`
and `floatingCatchment()` (see [Facility location](facility-location.md)).

## Moving a script over

| r5r | peabiru in JavaScript |
|---|---|
| `options(java.parameters = "-Xmx4G")`, `library(r5r)` | `import * as peabiru from "peabiru"`: no Java, no memory setting |
| `r5r_network <- build_network(data_path)` | `const network = await peabiru.buildNetwork({ pbf, gtfs: [{ name, data }], tif })`: the bytes of the files |
| `travel_time_matrix(r5r_network, origins, destinations, mode = ..., ...)` | `await peabiru.travelTimeMatrix(network, origins, destinations, { mode, ... })` |
| arguments in snake_case | options in camelCase (`departureDatetime`, `maxTripDuration`) |
| `data.frame` or `sf` points | columns `{ id, lon, lat }` or an array of `{ id, lon, lat }` objects, in WGS 84 |
| `POSIXct` | a string `"YYYY-MM-DD HH:MM:SS"` or a `Date` |
| a `data.table` result | an object of columns (arrays of strings and typed arrays) |
| an `sf` result | a GeoJSON `FeatureCollection` |
| `NA` | [`NA_INT32`](api.md#NA_INT32) in integer columns, `NaN` in double columns, `null` in strings |
| warnings | `onWarning` (default `console.warn`); those of the build also in `network.buildWarnings()` |
| `n_threads` | `nThreads` in `buildNetwork()`: workers, each with a copy of the network |
| `stop_r5()`, `rJava::.jgc()` | `network.free()` |
| `setup_r5()`, `download_r5()`, `r5r_cache()`, `r5r_sitrep()` | nothing to set up |
| `read_fare_structure(path)`, `write_fare_structure(fs, path)` | `readFareStructure(bytes)`, `writeFareStructure(fs)`: bytes, in the same file format |
| `get_gtfs_errors(r5r_network)` | `await getGtfsErrors([{ name, data }])` |
| `output_dir` | not available (no file system) |

Every call that reads or routes on a network is asynchronous: `await` it.
See [Coming from R or Python](r-python.md) for what JavaScript makes
different from peabiru's other packages, which applies here too.

## Differences

The differences from r5r 2.5.0 are deliberate, and the same in peabiru's
three packages; they are listed here as they apply to JavaScript.

### General

<!-- diff:no-java -->
- **No Java**: no JVM, no memory setting, no R5 jar. r5r's five functions
  that manage Java and its files (`setup_r5()`, `stop_r5()`,
  `download_r5()`, `r5r_cache()`, `r5r_sitrep()`) have nothing to manage
  here and do not exist. `version` and `coreVersion()` give the versions
  of the package and of its Rust core.

<!-- diff:result-type -->
- **Results** are objects of columns (arrays of strings, typed arrays) and
  GeoJSON `FeatureCollection`s where r5r returns `data.table`s and `sf`
  tables; the tables of a fare structure are objects of columns too.
  Column names, order and values are the same (see the table above for
  missing values).

<!-- diff:sf-any-crs -->
- **Geometries in another coordinate reference system** (R only). The R
  package of peabiru reprojects an `sf` input in any CRS to WGS 84, with a
  message, where r5r stops with an error. In JavaScript points are
  longitudes and latitudes, and scenario polygons and lines GeoJSON, in
  WGS 84 as GeoJSON requires: there is no CRS to reproject from.

<!-- diff:network-in-memory -->
- **The network lives in memory, and is saved only when asked**, built
  from the bytes of the files (`buildNetwork({ pbf, gtfs, tif })`) rather
  than from a directory: nothing is written anywhere (no `network.dat`, no
  `gtfs_errors.csv`). `network.toBytes()` gives a network as bytes, to
  keep or to send to another Worker, and `loadNetwork()` reads them back.
  r5r's `overwrite` and `temp_dir` have nothing to do and are not options.
  `network.free()` releases its memory.

<!-- diff:n-threads-build -->
- `buildNetwork()` takes `nThreads`, which r5r's `build_network()` does
  not have: here, the number of workers to route on, each with its own
  copy of the network (see [Threads and workers](threads.md)). It also
  takes `streetNames`, which keeps the names of the streets for
  [`streetEdges()`](api.md#streetEdges),
  [`drivingDirections()`](api.md#drivingDirections) and the directions of
  [`matchTrace()`](api.md#matchTrace), and `carHierarchy`, which prepares
  the car trips of `detailedItineraries()`, `tripOptions()` and
  `drivingDirections()` for large networks. `carOnly` keeps only the streets
  a car may use. `roadFeatures` records the tolls, ferries and unpaved streets
  for `avoid` of `detailedItineraries()` and `drivingDirections()`, and lets cars
  take the ferries; `surfaceSpeeds` slows cars down by the surface of the
  streets.

<!-- diff:verbose-progress -->
- `verbose` and `progress` are checked, but nothing is printed: no
  progress counter, no report of the build.

<!-- diff:error-classes -->
- **Errors**: most argument errors read as r5r's (both word them as
  checkmate does) in JavaScript's terms, with the option names in
  camelCase; see [Coming from R or Python](r-python.md#errors) for the
  terms, the error classes and the few cases worded differently. Messages
  never name r5r or its network argument.

<!-- diff:deprecated-args -->
- **Deprecated arguments**: r5r's deprecated arguments do not exist here:
  there is no `r5rCore` (its old name for the network argument) and
  `isochrone()` has no `sampleSize`. Giving one is an error, as any
  unknown option is.

### Where peabiru is deterministic and r5r is not

<!-- diff:gtfs-errors-order -->
- [`getGtfsErrors()`](network.md#gtfs-errors) reads the feeds again (r5r
  reads the `gtfs_errors.csv` its `build_network()` wrote) and lists the
  errors feed by feed, in the order gtfs-lib finds them; r5r's order is
  that of a Java `HashSet` and changes from run to run. The rows and
  columns are the same.

<!-- diff:elevation-strictmath -->
- In an [elevation raster](elevation.md) not in EPSG:4326, r5r reads one
  pixel or the other for a street point within nanometres (5e-8 m, 2e-13
  degrees) of a pixel boundary or of the raster's edge, depending on the
  last bits of the JVM's sines and cosines; peabiru reads the pixel Java's
  `StrictMath` gives, on every machine, and warns once with the number of
  such points.

<!-- diff:street-expanded -->
- r5r computes expanded and arrival matrices with a street mode alone, but
  reports the same trip for every minute, from a departure time taken from
  the computer's clock rather than from `departure_datetime`.
  `expandedTravelTimeMatrix()` and `arrivalTravelTimeMatrix()` throw
  `UnsupportedError` there: use `travelTimeMatrix()` for street modes.

<!-- diff:itineraries-frequency -->
- r5r refuses public transport itineraries on a network whose GTFS has a
  `frequencies` table (it asks for the feed to be converted with
  `gtfstools::frequencies_to_stop_times()`), because the departures of a
  Monte Carlo draw are not trips that run. `detailedItineraries()` routes
  them with expected waits and no draws: a frequency-based vehicle is
  boarded a minute plus half the headway after the traveller reaches the
  stop, the rows have a property `expected_wait` that marks those rides, a
  warning (`onWarning`) says so once per call, and the result is the same
  on every run. `suboptimalMinutes` must be 0 there. See
  [Detailed itineraries](itineraries.md#frequency-based-trips). On a
  network of timetables the itineraries are r5r's, but for the walk off
  the street at the end of a direct trip (next item).

<!-- diff:itineraries-off-street -->
- **The walk off the street at the end of a direct trip.** A point away
  from the streets is reached on foot, at `walkSpeed` whatever the mode,
  from where it meets the nearest street. r5r's travel-time matrices count
  that walk at both ends of a trip; its detailed itineraries count it at
  the origin only when the trip goes by a street mode alone (`WALK`,
  `BICYCLE` or `CAR`, and the direct trip among public transport
  itineraries). On r5r's Porto Alegre sample a pair of points 992 m and
  1,424 m from the streets is 57 minutes apart on foot in the matrix, both
  ways, and 33.4 and 40.6 minutes in the itineraries; and a public
  transport itinerary can take the direct walk over a ride whose last leg
  counts the walk. `detailedItineraries()` counts the walk at both ends:
  `segment_duration`, `total_duration`, `distance` and `total_distance` of
  a direct trip include the walk from the origin to the street and from
  the street to the destination, so that on foot the itinerary takes the
  time of `travelTimeMatrix()` (within a second; the matrix rounds down to
  whole minutes), and the direct option of `tripOptions()` is timed the
  same way. The `distance` of the first leg of a public transport trip
  includes the walk from the origin to the street (its duration already
  did, as in r5r; the last leg's line ends at the destination itself). The
  lines are r5r's: they run along the streets. For a pair whose two points
  meet the same street segment, see the item on it below.

### Where peabiru routes differently on purpose

<!-- diff:fares-frequency -->
- With a fare structure, r5r's `travel_time_matrix()`, `accessibility()`
  and `pareto_frontier()` board a trip of `frequencies.txt` only in the
  last period it has in the day (a later period, or a later trip of the
  same pattern, overrides an earlier one), so that before that period
  those trips are not ridden: the travel times are those of the
  timetabled trips, or of the street mode alone on a feed that is all
  frequencies, and r5r says nothing. peabiru's `travelTimeMatrix()`,
  `accessibility()` and `paretoFrontier()` board every trip at its first
  vehicle after the traveller is ready, in whichever period that falls,
  as without fares. On such networks the results with fares differ from
  r5r's (on the São Paulo sample at 14:00, 270 of 729 pairs are faster
  than on foot with fares, 272 without, where r5r gives the walking
  times); on a network of timetables they are r5r's. See
  [Fares](fares.md).

<!-- diff:itineraries-car-fastest -->
- r5r's `detailed_itineraries()` searches for a trip by car toward the
  destination with an estimate of the time left that takes the car at 8
  km/h, far below the speed of the streets, so the search is not exact: for
  most pairs it returns a slower, often longer route than the fastest one,
  slower than its own `travel_time_matrix()`. On r5r's Porto Alegre sample
  (95 points, 8,742 pairs), its car itineraries take a median of 4.5 minutes
  more than the matrix (11.8 at the 90th percentile, up to 31.9), and a pair
  the matrix reaches within `max_trip_duration` may have no car itinerary.
  peabiru's trip by car (in `detailedItineraries()`, alone or as the direct
  trip with `mode: ["CAR", "TRANSIT"]`, and the direct option of
  `tripOptions()`) takes the fastest route: its time is the matrix's to the
  second (the matrix counts the turn from the last street onto the
  destination's street segment too: see the next item), and less than a
  minute more in the result, as the matrix rounds down to whole minutes. Of
  those pairs, 846 keep r5r's time (within 9 seconds) and 7,896 are faster,
  by a median of 4.3 minutes and up to 31.5: their durations, distances,
  lines and `osm_id_list` differ from r5r's. With `shortestPath: true` and
  public transport, the faster car trip may replace r5r's public transport
  trip. Inside a turn restriction, two ways of reaching a street are
  compared by their time, where r5r keeps the first to arrive (and so does
  its matrix); peabiru's matrix compares them by time too (see the item
  after the next), so the itinerary is never faster than the matrix. The
  trips on foot and by bicycle are r5r's (but for the last two items of this section); the legs by car to and from public transport (`modeEgress:
  "CAR"`, car access) take r5r's routes, timed to the destination as in the
  next item.

<!-- diff:car-turn-at-destination -->
- r5r times the last stretch of a trip by car, from the street corner to the
  point's place on its street segment, by adding that part of the segment to
  the earliest time at either end of the segment: without the turn from the
  street the car arrives by onto the segment, and at the speed of the
  segment's forward direction both ways. peabiru counts that turn (0, 10, 30
  or 90 seconds; a turn restriction that forbids it is kept) and the speed
  of the direction driven, as its trip by car in `detailedItineraries()`
  does. Travel times by car are therefore r5r's or longer, by up to 90
  seconds before the rounding to whole minutes (in a handful of pairs a
  minute shorter, where the direction driven is faster than the forward
  one): in `travelTimeMatrix()`, `expandedTravelTimeMatrix()`,
  `arrivalTravelTimeMatrix()`, `accessibility()`, `isochrone()` and
  `paretoFrontier()` with `mode: "CAR"`, in the direct trip by car with
  `mode: ["CAR", "TRANSIT"]`, and in the legs by car from public transport
  to the destination (`modeEgress: "CAR"`). The times to the stops of a car
  access do not change for this reason (stops are at street vertices; but
  see the next item). On r5r's Porto Alegre sample (1,227 points, 1,483,605
  pairs, 120 minutes at most), 270,072 pairs take one minute more than in
  r5r, 2 take two more and 5 one less; on the Sao Paulo sample (323 points),
  19,893 of 104,329 pairs take one minute more and 135 two more. Walking times are r5r's (for cycling
  times see the item on the parts of the end street segments below).

<!-- diff:car-fastest-in-restrictions -->
- A turn restriction forbids (or requires) a turn at the end of a street, or
  of a sequence of streets. A car search keeps apart the ways of reaching a
  street that are in the middle of such a restriction, since they may not
  turn where others may; of the ways with the same progress through the same
  restrictions, r5r keeps the first to reach the street, even when a later
  one is faster. peabiru keeps the fastest, so its travel times by car are
  the fastest times the network allows, and its trips by car in
  `detailedItineraries()` take them to the second (but for the rounding of
  the part of the last segment). Times can only be shorter than by r5r's
  rule, in `travelTimeMatrix()`, `expandedTravelTimeMatrix()`,
  `arrivalTravelTimeMatrix()`, `accessibility()`, `isochrone()` and
  `paretoFrontier()` by car, the direct trip by car with `mode: ["CAR",
  "TRANSIT"]`, the legs by car from public transport to the destination
  (`modeEgress: "CAR"`) and the times to the stops of a car access. Only
  networks with turn restrictions change; r5r's Porto Alegre and Sao Paulo
  samples have none. On the city of Porto Alegre (1,354 turn restrictions,
  1,536 points of a 700 m grid, 1,601,519 pairs within 120 minutes), 12,943
  pairs take a minute less than by r5r's rule and none more. Against r5r
  2.5.0, on the streets without GTFS feeds and with the previous item: 7,812
  pairs take one minute less, 1,334,243 the same, 257,598 one more, 1,313
  two more, and 553 three to five more (where a turn restriction forbids the
  turn onto the destination's street segment, and the car goes round).

<!-- diff:car-restrictions-on-cut-streets -->
- In r5r a turn restriction does not survive the cutting of its streets. A
  transit stop that is not at a corner cuts the street segment it is on in
  two, and so does a park-and-ride, and the restrictions stay on the first
  half, where the turn cannot be made. A forbidden turn is then allowed, and
  a mandatory one can close the street to cars. Of a via way that other
  streets cut in several segments, r5r keeps the last one alone, with the
  same effect. peabiru writes the restrictions anew when a street is cut,
  also by the stops a scenario adds, and keeps all the segments of a via
  way, so that they always mean the turns they mean in OpenStreetMap; a
  relation whose ways do not go on from one another is left out. Travel
  times by car change, in both directions, in every function that has them
  (by car alone, in the access by car to public transport and in the egress
  from it), and only on networks with turn restrictions; those on foot, by
  bicycle and by public transport with them do not. On the city of Porto
  Alegre (1,354 turn restrictions, 1,536 points of a 700 m grid) with its
  two GTFS feeds, 132 restrictions lost their turn in this way, and of the
  1,601,474 pairs r5r has within 120 minutes by car 1,049,612 take the same
  time as in r5r 2.5.0, 143,948 one minute less, 197,392 two to fourteen
  less and 210,522 one or more longer (by the previous items). Without the
  feeds 57 restrictions were lost, and keeping them makes 865 pairs take a
  minute more.

<!-- diff:linking-at-far-longitudes -->
- r5r places a point on its street with longitudes divided by the cosine of
  the latitude, in numbers that have no room for the result where the
  degrees of longitude are more than 214.7 times that cosine: in New Zealand
  but for the far north, in most of Alaska, in the north-west of Canada, in
  the east of Siberia and in the far north of Greenland. There every
  longitude becomes the same, and points are put elsewhere along their
  street, or on another one. peabiru puts them where they are. In a made-up
  town at the coordinates of Wellington, 330 of 400 points move by more than
  a metre, by up to 127, and 20% of the walking times, 6% of those by
  bicycle and 4% of those by car by more than 30 seconds. Transit stops and
  park-and-rides are linked by the same rule. Everywhere else the places are
  r5r's.

<!-- diff:bicycle-closed-directions -->
- OpenStreetMap closes a direction of a street to bicycles with
  `bicycle:forward` or `bicycle:backward` and a value such as `no` or
  `use_sidepath`. r5r takes such a street for one-way in the other
  direction. This opens a one-way street to bicycles against the traffic,
  where only the direction of the traffic was closed, and when both
  directions are closed it leaves the forward one open. In peabiru each tag
  closes its own direction, whatever the other tags of the street say, and
  never opens the other. Bicycle times become longer, and only near these
  streets: of the streets of OpenStreetMap about 480 one-way ones have the
  direction of the traffic closed, and about 200 both directions (January
  2027). In Helsinki one street changes, and 1 of 336,727 pairs of points
  takes a minute more; on the city of Porto Alegre and on r5r's samples none
  does.

<!-- diff:bicycle-end-parts -->
- A point meets the streets on a street segment (the street between two
  intersections), and a trip by bicycle starts and ends on the part of that
  segment between the point and the segment's ends. r5r rides the parts at
  the origin at `bikeSpeed` whatever the segment allows, and times the part
  at the destination by the mode its search arrives with at the end of the
  segment. peabiru times each part as that direction of the segment lets a
  cyclist travel it: ridden at `bikeSpeed` where cycling is allowed at
  `maxLts`; walked at `walkSpeed` where it is not (a street above `maxLts`,
  or one that forbids cycling that way) and walking is allowed; ridden where
  neither is. Between two points on the same segment, a direction ridden
  goes straight along it, as before; a direction walked is compared with the
  trip round the segment's ends, and the faster is taken. The bicycle trip
  of `detailedItineraries()` (and the direct option of `tripOptions()`)
  times those parts alike, so it takes the matrix's seconds, where r5r's
  itineraries were up to 25.9 minutes slower than its matrix on the city of
  Porto Alegre. Bicycle times are therefore r5r's where neither point meets
  a segment walked in either direction, and always with `maxLts: 4` (a point
  links by bicycle only to a segment cyclists may ride both ways); otherwise
  they are longer, by at most the walk of the walked parts less their ride.
  This holds for `travelTimeMatrix()`, `expandedTravelTimeMatrix()`,
  `arrivalTravelTimeMatrix()`, `isochrone()` and `detailedItineraries()` by
  bicycle (and `accessibility()`, which is r5r's or lower), for the direct
  trip by bicycle with `mode: ["BICYCLE", "TRANSIT"]` and for the bicycle
  access to the stops; the bicycle leg from public transport to the
  destination (`modeEgress: "BICYCLE"`) does not change (it is timed from a
  table of distances, which does not look at the level of traffic stress).
  The parts have no slope cost, as before. On r5r's Porto Alegre sample
  (1,227 points, `maxLts: 2`, 120 minutes at most), 504,259 of 1,452,296
  pairs take longer (275,505 by one minute, 124,999 by two, 103,755 by three
  or more, up to 16) and 3,158 go beyond 120 minutes; on the Sao Paulo
  sample (323 points), 40,302 of 104,329 pairs take longer (25,028 by one
  minute, up to 7). With a logistic decay at 30 minutes, accessibility by
  bicycle falls by 3.1% (Porto Alegre) and 2.7% (Sao Paulo) in total.
  Walking and driving do not change.

<!-- diff:itineraries-same-segment -->
- When the origin and the destination meet the same street segment (the
  street between two intersections), r5r's travel-time matrices go straight
  along the segment, but its detailed itineraries reach the destination only
  from one of the segment's two ends: the trip goes to a corner and comes
  back. On r5r's Porto Alegre sample, of 2,454 pairs of points 10 to 250 m
  apart, 414 walking itineraries, 358 by bicycle and 729 by car take that
  detour, 2.0, 1.0 and 2.1 minutes slower than the matrix at the median (up
  to 16.6, 4.7 and 6.2). peabiru's direct trip (in `detailedItineraries()`,
  alone or as the direct trip among public transport itineraries, and the
  direct option of `tripOptions()`) goes straight along the segment when the
  mode may travel it in that direction and that is faster than the detour.
  On foot it then takes the time of `travelTimeMatrix()` (the same seconds;
  its minutes are the matrix's to one minute up, since the matrix rounds
  down), and so does a car where the segment has the same speed both ways; a
  one-way street is driven in its direction only (as in r5r, a car point
  links only to a street it may drive both ways). A bicycle rides along the
  segment where it may ride it (its permissions and `maxLts`) and is walked
  at `walkSpeed` where it may not but walking is allowed, and takes the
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
- Elevation voids and values beyond +/-3276.7 m are stored wrapped around,
  as R5 stores them (16-bit integers of decimetres: SRTM's -32768 becomes
  0 m, -9999 becomes 3108.2 m; a NaN no-data value is stored as 0 m), so
  the slope costs are the same as r5r's; peabiru warns, counting them and
  the samples equal to the raster's no-data value, where r5r is silent.
  The pixel read with `StrictMath` (above) also warns.

### Errors where r5r fails later or routes on corrupted values

<!-- diff:errors-instead-of-failures -->
- peabiru throws an error of its own that says what is wrong where r5r
  lets a value through and then fails, in Java or in R: empty
  `percentiles`; an `arrivalDatetime` that is not a date and time; a
  fractional `zoom` in `isochrone()`; a `carspeedScale` of `NaN`; a
  missing destination id; `isochrone()` with no origins; a scenario value
  that is not a number; `writeFareStructure()` with something that is not
  a fare structure; a fare structure with a column that is not one of its
  table's, whose fare type is not in `fares_per_type`, or that leaves out
  a route of the network.

<!-- diff:scenario-wrap -->
- [Scenarios](scenarios.md) whose car speeds R5's 16-bit centimetres per
  second would wrap around or bring to 0 or less (a negative factor or
  speed in `newCarspeeds`, a polygon `scale` of `Infinity` or 0, a
  `carspeedScale` far above 1), and a `carspeedScale` beyond the range of
  a 32-bit float, are errors; r5r routes on the wrapped speeds, hands R5
  `Infinity`, or fails dividing by zero. Polygons that are not valid, and
  ties between polygons that peabiru cannot settle exactly as R5 does, are
  errors too. r5r warns that a scenario drops the slope costs of elevation
  on every network; peabiru only on a network that has elevation.

### What peabiru refuses

These are errors that say so, where r5r computes something:

<!-- diff:refuse-fare-calculators -->
- R5's own fare calculators (a `fareStructure` with a `type`):
  `UnsupportedError`.

<!-- diff:refuse-elevation-formats -->
- An elevation raster other than a one-band GeoTIFF, north up,
  uncompressed or compressed with LZW, Deflate or PackBits, in EPSG:4326
  or one of the systems listed in [Elevation](elevation.md#rasters), given
  by its EPSG code in the file; and a street point that `StrictMath` puts
  on a projected raster's outer edge (r5r fails there too). There is one
  raster, `tif`, by construction.

<!-- diff:refuse-multiple-pbf -->
- r5r takes one of several `.pbf` files in its data directory; here there
  is one `pbf` by construction.

<!-- diff:car-egress-history -->
- `detailedItineraries()` with `modeEgress: "CAR"`: where a car search
  crosses a turn restriction with two or more via ways, r5r's itineraries
  can depend on the searches that ran before (R5 reverses those via edges
  in place); peabiru returns what r5r gives on a freshly built network for
  that pair alone with one thread, with a warning (`onWarning`) naming the
  pairs some other order would change. In r5r a car matrix, accessibility
  or Pareto frontier computed after such a call could differ too (none did
  on Porto Alegre); peabiru's are those of a fresh network. See
  [Detailed itineraries](itineraries.md#car-egress-and-turn-restrictions).

### Output details

<!-- diff:write-fare-zip -->
- `writeFareStructure()` writes the same CSV files as r5r's
  `write_fare_structure()`, deflated in the same order, but the bytes of
  the archive differ from r5r's (which also holds file dates); each
  package reads the other's files. As in r5r 2.5.0, `debugPath` and
  `debugInfo` are kept in the structure and no debug file is written.

<!-- diff:isochrone-make-valid -->
- `isochrone()` returns the polygons r5r hands to `sf::st_make_valid()`,
  without that last rebuild with s2: they cover the same areas but their
  vertices are not snapped to 1e-7 degrees, the rings of one polygon may
  touch at a vertex, and they are always `MultiPolygon`s.

<!-- diff:platform-order -->
- r5r loads the GTFS feeds of its directory in the order the operating
  system lists it (see [Feed order](r-python.md#feed-order)); here the
  order is that of the `gtfs` array. r5r's isochrone rings start where
  isoband, built with the platform's C++ library, puts them (libc++ on
  macOS, libstdc++ on Linux and Windows); the JavaScript package gives the
  macOS order on every platform, and its polygon coordinates can differ in
  the last digits (about 1e-14 degrees), because WebAssembly has its own
  `sinh` and `atan`. The line isochrones are identical.

### What only JavaScript does differently

- `outputDir` (writing results to CSV files) has no file system to write
  to: any value but `null` throws `UnsupportedError`.
- `getGtfsErrors()` takes the feeds' bytes, as `buildNetwork()` does,
  since a network does not keep them; `readFareStructure()` takes the
  bytes of a `.zip` file and `writeFareStructure()` returns them.
- `nThreads` is a number of workers, each with its own copy of the
  network; an `AbortSignal` in `signal` stops a call.
- Dates and times can be `Date`s, read in the runtime's local time zone;
  strings `"YYYY-MM-DD HH:MM:SS"` are read as they are written.
- An option that is not one of the function's options is an error.

## Citing r5r

Pereira, R. H. M., Saraiva, M., Herszenhut, D., Braga, C. K. V., & Conway,
M. W. (2021). r5r: Rapid Realistic Routing on Multimodal Transport
Networks with R5 in R. *Findings*, 21262.
<https://doi.org/10.32866/001c.21262>
