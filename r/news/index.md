# Changelog

## peabiru 0.1.10

- [`isochrone()`](../reference/isochrone.md) no longer stops with “Found
  polygons without undefined interior/exterior relationship” when every
  vertex of one ring of a polygon lies on the ring around it (seen by
  car on the Recife metropolitan region, at `zoom = 11` and 45 minutes).
  Isochrones that were returned before are unchanged.

- By bicycle, the parts of the streets at the two ends of a trip
  (between each point and the corners of its street segment) are ridden
  only where the street lets a cyclist ride that way at `max_lts`, and
  walked at `walk_speed` where it does not (a street above `max_lts`, or
  one that forbids cycling that way); they were ridden at the origin
  whatever the street allows, and timed at the destination by the mode
  the search arrived with, as in r5r. **Bicycle travel times change, and
  only become longer**: in
  [`travel_time_matrix()`](../reference/travel_time_matrix.md),
  [`expanded_travel_time_matrix()`](../reference/expanded_travel_time_matrix.md),
  [`arrival_travel_time_matrix()`](../reference/arrival_travel_time_matrix.md),
  [`isochrone()`](../reference/isochrone.md) and
  [`accessibility()`](../reference/accessibility.md) (lower) by bicycle,
  and in the direct trip and the bicycle access with
  `mode = c("BICYCLE", "TRANSIT")`. A time is unchanged where neither
  point meets a street walked in either direction, and always with
  `max_lts = 4`. On r5r’s Porto Alegre sample (1,227 points,
  `max_lts = 2`), 504,259 of 1,452,296 pairs take longer (median 1
  minute, up to 16) and 3,158 go beyond 120 minutes; on its Sao Paulo
  sample, 40,302 of 104,329 (up to 7).
  [`detailed_itineraries()`](../reference/detailed_itineraries.md) times
  those parts the same way, so a bicycle trip now takes the matrix’s
  time (it was up to 25.9 minutes slower on the city of Porto Alegre),
  and can come out a little shorter than before where it used to take
  the slower end of the destination’s segment. The bicycle leg from
  public transport to the destination (`mode_egress = "BICYCLE"`),
  walking and driving do not change. This is a difference from r5r (see
  the article “Compared with r5r”).

- [`detailed_itineraries()`](../reference/detailed_itineraries.md):
  between two points on the same street segment (the street between two
  intersections), the direct trip now goes straight along the segment
  when the mode may travel it in that direction and that is faster, as
  [`travel_time_matrix()`](../reference/travel_time_matrix.md) does; it
  went to an end of the segment and back. Also the direct trip with
  public transport and the direct option of
  [`trip_options()`](../reference/trip_options.md). These itineraries
  change: their times, distances, lines (the piece of the segment
  between where the two points meet it) and `osm_id_list` /
  `edge_id_list`. On r5r’s Porto Alegre sample, of 2,454 pairs of points
  10 to 250 m apart, 414 walking, 358 cycling and 729 car itineraries
  change; on foot they now take the matrix’s time (they were 2.0 minutes
  slower at the median, up to 16.6). A one-way street is driven in its
  direction only. A bicycle is walked along a segment it may not ride
  (`max_lts`), at `walk_speed`, as the matrix now times it (see the
  first item); the trip goes round where that is faster than walking
  along. The same point as origin and destination is a trip of no length
  along the street. Other pairs, the legs to and from public transport
  and the matrices do not change. This is a difference from r5r (see the
  article “Compared with r5r”).

- [`assign_demand()`](../reference/assign_demand.md) has a new argument
  `capacity_limit` (default `FALSE`). With `capacity_limit = TRUE` (and
  a `capacity`; method `"shortest"`) a vehicle takes no more than its
  capacity: those on board keep their places, the room left goes to
  those who reached the stop first, and those left behind go on from
  that stop at that time by a later vehicle, another line or a walk,
  never on a vehicle that refused them; those who then cannot arrive
  within `max_trip_duration` are not served. `segments`, `stops`,
  `routes` and `trips` gain `denied_boardings` (the boardings refused; a
  traveller refused twice counts twice) and `denied_travellers` (the
  travellers refused there, each counted once; a traveller refused at
  two stops counts at both, and once in `pairs`), and `pairs` gains
  `denied`, `not_served` and `extra_time`; the means of `pairs` are then
  those of the trips served. The tables do not depend on `n_threads`.
  Without it nothing changes.

- [`assign_demand()`](../reference/assign_demand.md) with `capacity` and
  method `"shortest"`: **the `capacity` and `load_factor` of
  frequency-based trips change**, and so does the `max_load_factor` of
  `routes`. A period of a frequency-based trip counted a fractional
  number of vehicles on a segment, `(last - first) / headway + 1` from
  the expected boardings of its passengers; it now counts whole
  vehicles, one per headway from the start of the period, from the first
  to the last with passengers there (a passenger boarded at an expected
  time is on the vehicle of the headway it falls in), as
  `capacity_limit = TRUE` counts them. A period changes by less than one
  vehicle either way: on the Sao Paulo sample (vehicles of 80, 60
  minutes from 14:00) the period of 14:00 of `2002-10` at
  `spo_gtfs:6714596` had a capacity of 516.44 and has 480 (6 vehicles),
  and the `max_load_factor` of the routes moves by up to 0.017. Loads,
  networks of timetables and method `"frequency_share"` do not change.

- Travel times by car count the turn onto the destination’s street
  segment. The time by car to a point was the earliest time at either
  end of the point’s segment plus the part of the segment up to the
  point, at the speed of the segment’s forward direction, as in r5r,
  without the turn from the street the car arrives by onto the segment.
  That turn (0, 10, 30 or 90 seconds) is now counted, with the speed of
  the direction driven, as
  [`detailed_itineraries()`](../reference/detailed_itineraries.md)
  counts it. **Car travel times change**: in
  [`travel_time_matrix()`](../reference/travel_time_matrix.md),
  [`expanded_travel_time_matrix()`](../reference/expanded_travel_time_matrix.md),
  [`arrival_travel_time_matrix()`](../reference/arrival_travel_time_matrix.md),
  [`accessibility()`](../reference/accessibility.md),
  [`isochrone()`](../reference/isochrone.md) and
  [`pareto_frontier()`](../reference/pareto_frontier.md) with
  `mode = "CAR"`, in the direct trip by car with
  `mode = c("CAR", "TRANSIT")` and with `mode_egress = "CAR"`. A time is
  r5r’s or longer, by up to 90 seconds before rounding to whole minutes:
  on r5r’s Porto Alegre sample, 270,072 of 1,483,605 pairs take one
  minute more, 2 take two more and 5 one less; on its Sao Paulo sample
  19,893 of 104,329 pairs take one minute more and 135 two more. A car
  itinerary now takes the matrix’s time to the second (on networks with
  turn restrictions too: see the next item). Walking, cycling and public
  transport without a car do not change. This is a difference from r5r
  (see the article “Compared with r5r”).

- Travel times by car through turn restrictions are the fastest. Of the
  ways of reaching a street in the middle of the same turn restrictions,
  the car search of the matrices kept the first to reach the street,
  whatever its time, as r5r does; it now keeps the fastest. **Car travel
  times change on networks with turn restrictions, and only become
  shorter**, in the same functions as the previous item and in the times
  to the stops of a car access: on the city of Porto Alegre (1,354 turn
  restrictions, 1,601,519 pairs of a 700 m grid) 12,943 pairs take a
  minute less. A car itinerary was up to 38 seconds faster than the
  matrix in 1,253 of 32,576 pairs there; now it takes the matrix’s time
  to the second. r5r’s sample networks have no turn restrictions and do
  not change. This is a difference from r5r (see the article “Compared
  with r5r”).

## peabiru 0.1.9

- [`detailed_itineraries()`](../reference/detailed_itineraries.md): the
  trip by car takes the fastest route (also the direct car trip with
  `mode = c("CAR", "TRANSIT")`, and the direct option by car of
  [`trip_options()`](../reference/trip_options.md)). The search toward
  the destination estimated the time left at 8 km/h, far below the speed
  of the streets, and returned slower, often longer routes than the
  fastest one. Car itineraries therefore change: their times, distances,
  lines and `osm_id_list`, for most pairs. They now agree with
  `travel_time_matrix(mode = "CAR")`: the same time but for the turn
  from the last street onto the destination’s street segment, which the
  itinerary counts and the matrix does not (up to 1.5 minutes). On r5r’s
  Porto Alegre sample, of 8,742 pairs, the itinerary was slower than the
  matrix by a median of 4.5 minutes and up to 33.3; now by 0.7 and up to
  1.5 (the matrix rounds down to whole minutes). Pairs the matrix
  reaches within `max_trip_duration` all have a car itinerary (on the
  city of Porto Alegre, 13 of 11,130 had none). With
  `shortest_path = TRUE` and public transport, a car trip may now beat
  the public transport trip chosen before. Walking and cycling
  itineraries and the legs by car to and from public transport do not
  change. Car itineraries take about 1.4 times as long to compute;
  walking and cycling ones are faster. This is a difference from r5r
  (see the article “Compared with r5r”).

- `assign_demand(by_trip = TRUE)` adds a fifth table, `trips`: the
  passengers of each trip between consecutive stops of its pattern,
  which joins to the tables `trips`, `stop_times` and `frequencies` of
  [`transit_patterns()`](../reference/transit_patterns.md). A trip of
  the timetable is one vehicle; a frequency-based trip has one row per
  period of ‘frequencies.txt’, all the vehicles of the period together.
  Summed over the trips the loads are those of `segments`, and the other
  four tables do not change. Only with `method = "shortest"`:
  `by_trip = TRUE` is an error with `method = "frequency_share"`.

- [`assign_demand()`](../reference/assign_demand.md) has a new argument
  `capacity`, the passengers a vehicle carries (one number, or a table
  by `route_id` and `direction_id` or by `mode`), to report the load
  against it: `segments` and `trips` gain `capacity` and `load_factor`,
  `routes` gains `max_load_factor` and the two stops where it is (`NA`
  for routes without a capacity). Where the demand goes does not change:
  a `load_factor` above 1 says where the travellers would not fit. Both
  methods.

- [`build_network()`](../reference/build_network.md) has a new argument
  `cache` (default `FALSE`). With `cache = TRUE` the network is kept in
  the file `peabiru.network` of `data_path` and read from there on the
  next call, in a fraction of the time of a build, while the `.pbf`, the
  GTFS feeds (in the order the directory lists them) and, with slope
  costs, the `.tif` raster have the same names, sizes and modification
  times and the options are the same; otherwise the network is built and
  the cache replaced. A cache that is cut short, damaged or of another
  version is never an error, and a directory that cannot be written
  gives a warning of class `peabiru_cache_not_saved`. With
  `cache = TRUE`, `overwrite = TRUE` builds the network and replaces a
  valid cache. The ‘Python’ package and the command-line tool use the
  same file. Networks saved by 0.1.8 still load.

- [`travel_time_matrix()`](../reference/travel_time_matrix.md),
  [`accessibility()`](../reference/accessibility.md) and
  [`pareto_frontier()`](../reference/pareto_frontier.md) with a
  `fare_structure` now ride trips given by frequencies
  (`frequencies.txt`) in every period of the day: each trip is boarded
  at its first vehicle after the traveller is ready, in whichever of its
  periods that vehicle runs, as without fares. Before, such a trip was
  boarded only in the last period it has in the day. **Results with
  fares on networks with frequency-based trips change** (on the sample
  network at 14:00 the matrix with fares was the walking matrix; it now
  rides the subway and the buses); networks of timetables give the same
  results as before. This is a deliberate difference from r5r (see the
  article “Coming from r5r”). The message of class
  `peabiru_fare_frequency`, added in 0.1.8 to say that those trips were
  not ridden, is removed.

- [`detailed_itineraries()`](../reference/detailed_itineraries.md): the
  trip by the street mode alone counts the walk off the street at both
  ends. A point away from the streets is reached on foot (at
  `walk_speed`, whatever the mode) from where it meets the nearest
  street; [`travel_time_matrix()`](../reference/travel_time_matrix.md)
  counted that walk at both ends, the itinerary at the origin only. Its
  `segment_duration`, `total_duration`, `distance` and `total_distance`
  now include the walk from the street to the destination, and its
  distance the walk from the origin to the street too, so that on foot
  an itinerary takes the matrix’s time (which is given in whole minutes,
  rounded down). On the Porto Alegre sample, 382 of 1,104 pairs of a
  grid with points far from the streets walked more than 2 minutes less
  in the itinerary than in the matrix, up to 24 minutes; now 2 do, both
  of points on the same street segment. A public transport itinerary
  therefore takes the ride where the direct trip was faster only because
  it left that walk out, and
  [`trip_options()`](../reference/trip_options.md) times its direct
  option the same way. The first leg of a public transport trip counts
  the walk from the origin to the street in its `distance` (its duration
  counted it already). The lines do not change. This is a difference
  from r5r, whose itineraries leave the walk at the destination out (see
  the article “Compared with r5r”).

## peabiru 0.1.8

- New function [`assign_demand()`](../reference/assign_demand.md): a
  table of demand (`from_id`, `to_id`, `trips`) is loaded on the public
  transport network. It returns four tables: `segments` (the passengers
  each trip pattern carries between consecutive stops, which joins to
  `pattern_stops` of
  [`transit_patterns()`](../reference/transit_patterns.md)), `stops`
  (boardings, alightings and transfers), `routes` (boardings,
  passenger-kilometres, passenger-hours and the largest load of each
  route and direction) and `pairs` (the trips of each pair assigned to
  public transport, made by the street mode alone, and left without a
  trip, with mean times). The trips of a pair are spread evenly over the
  departure minutes of `time_window` and those of a minute all take the
  fastest trip of that minute (`method = "shortest"`, the default):
  vehicles have no capacity, travel times do not change with the loads,
  and the demand of a pair is not divided among lines that serve it
  about as well. On a network with frequency-based trips the waits are
  expected ones, as in [`trip_options()`](../reference/trip_options.md),
  and nothing is drawn at random. The tables do not depend on
  `n_threads`. See `vignette("demand-assignment")`.
- `assign_demand(method = "frequency_share")` shares the demand among
  lines by frequency, with the same tables and columns. The service of
  the time window is read as lines, each trip pattern with a frequency
  (its departures from the first stop in the window over the length of
  the window) and mean times between stops, and a traveller follows the
  strategy of least expected time (Spiess and Florian, 1989,
  <doi:10.1016/0191-2615(89)90034-9>): at each stop the first vehicle to
  come of the attractive lines is boarded, after 60 s and `wait_factor`
  (0.5 by default) times their combined headway, and the passengers at
  the stop are shared among those lines in proportion to their
  frequencies. Streets, walks between stops and limits are those of
  `"shortest"` (`max_rides` at most 8; `max_trip_duration` limits the
  expected time). All the trips of a pair are assigned, direct or
  unassigned together, and the times of `pairs` are expected values.
  There is no capacity.
- New function
  [`apply_transit_scenario()`](../reference/apply_transit_scenario.md):
  a new network with the timetable of public transport changed, which
  every function takes like any other network, while the one it came
  from stays as it was. The modifications are made by
  [`scale_frequency()`](../reference/scale_frequency.md) (more or fewer
  departures), [`remove_trips()`](../reference/scale_frequency.md) and
  [`adjust_speed()`](../reference/scale_frequency.md) (faster or slower
  running, on the whole trip or between two stops), each for the trips
  of one or several routes, optionally narrowed by `direction_id`,
  `pattern`, `trip_id` and a time of day; they are applied in order, and
  one that selects no trip is an error that says why. The two networks
  share the streets and the stops in memory, so a scenario takes a
  fraction of a second.
  [`transit_scenario_summary()`](../reference/apply_transit_scenario.md)
  gives one row per modification with what it changed, and
  [`save_network()`](../reference/save_network.md) keeps a scenario with
  its summary.
- New modifications of public transport scenarios, for
  [`apply_transit_scenario()`](../reference/apply_transit_scenario.md):
  [`add_stops()`](../reference/add_route.md) adds stops (linked to the
  streets as those of a feed),
  [`add_route()`](../reference/add_route.md) a route that runs by
  headway along a list of stops, with the times between them given or
  taken from a speed along the streets, and
  [`reroute()`](../reference/add_route.md) sends trips of a route
  another way between two of their stops, through other stops or none.
  [`transit_scenario_summary()`](../reference/apply_transit_scenario.md)
  has one more column, `stops_added`. A scenario with new stops has its
  own copy of the streets; the others still share them with the network
  they came from.
- [`detailed_itineraries()`](../reference/detailed_itineraries.md) now
  routes public transport on a network whose ‘GTFS’ has frequency-based
  trips (`frequencies.txt`), which used to be an error. Such trips have
  no timetabled departure, so the itineraries have expected waits and no
  random draws, by the search of
  [`trip_options()`](../reference/trip_options.md): a vehicle is boarded
  a minute (the minimum time to board) plus half the headway after the
  traveller reaches the stop; where `exact_times` is 1, at its scheduled
  departures. The result has one more column, `expected_wait`, after
  `wait`, that marks the rides boarded at an expected time; a message of
  class `peabiru_expected_wait` says so once per call; and the result is
  the same on every call. With `shortest_path = FALSE` the alternatives
  are the trip by the street mode alone and the fastest trip of each
  departure minute, one per sequence of routes, and `suboptimal_minutes`
  must be 0. Networks without frequency-based trips give the same
  itineraries as before.
- [`trip_options()`](../reference/trip_options.md): periods of
  frequency-based trips with `exact_times = 1` are now scheduled
  departures in full: `start_time`, `start_time + headway_secs`, …
  strictly before `end_time` (a departure at `end_time` itself used to
  be boarded), each boarded like a scheduled trip (strictly after the
  traveller is ready, where a departure at that very second used to be
  boarded).
- New functions [`save_network()`](../reference/save_network.md) and
  [`load_network()`](../reference/save_network.md): a network built by
  [`build_network()`](../reference/build_network.md) is written to a
  file and read back, in this or another session, in a fraction of the
  time of building it, with the same results in every function. The file
  is in a binary format of peabiru’s own, shared with the ‘Python’ and
  ‘JavaScript’ packages; it is checked when read, and a file that is
  incomplete, damaged or of another version of the format is an error
  that says so. Saving writes a temporary file beside the target and
  renames it when complete, so that an interrupted save leaves no
  incomplete file under the name asked for.
- New function [`transit_patterns()`](../reference/transit_patterns.md):
  the trip patterns of a network, the stops of each, its trips and, with
  `stop_times = TRUE`, the time of every trip at every stop, as tables.
- [`transit_patterns()`](../reference/transit_patterns.md) has a table
  `frequencies`: the periods of the trips of `frequencies.txt`
  (`trip_id`, `pattern`, `start`, `end`, `headway`, `exact_times`).
- New function [`transit_supply()`](../reference/transit_supply.md):
  what the timetable offers on a date per route and direction (or route,
  or trip pattern) and time band: trips, headways, running times, length
  and speed of the line, vehicle-hours and vehicle-kilometres, and a
  planning estimate of the cycle time and of the vehicles that keep the
  headway.
- New function [`transit_vehicles()`](../reference/transit_vehicles.md):
  the vehicles that run the trips of a date, trip by trip. A block of
  the feed (`block_id`) is a vehicle; the other trips of a route are
  chained at the stops where they end and start, which gives the fewest
  vehicles without empty runs. It returns the trips of each vehicle, the
  vehicles in service along the day and a summary per route.
- [`detailed_itineraries()`](../reference/detailed_itineraries.md) and
  [`trip_options()`](../reference/trip_options.md) gain `ride_details`:
  the trip, pattern, direction and stops of each ride (`trip_id`,
  `pattern`, `direction_id`, `board_stop_id`, `alight_stop_id`,
  `board_stop_sequence`, `alight_stop_sequence`), with or without
  geometry. Joined to the tables of
  [`transit_patterns()`](../reference/transit_patterns.md) they give the
  stops a ride passes and the time at each.
- [`travel_time_matrix()`](../reference/travel_time_matrix.md),
  [`accessibility()`](../reference/accessibility.md) and
  [`pareto_frontier()`](../reference/pareto_frontier.md) with a
  `fare_structure`, on a network with frequency-based trips
  (`frequencies.txt`), now say what they have always done: when fares
  are counted, such a trip is boarded only in the last period it has in
  the day, so that earlier in the day those trips are not ridden and the
  travel times are those of the timetabled trips, or of the street mode
  alone where there are none (as on the sample network). A message of
  class `peabiru_fare_frequency` says so once per call. The results do
  not change.
  [`detailed_itineraries()`](../reference/detailed_itineraries.md) and
  [`trip_options()`](../reference/trip_options.md) ride those trips with
  fares, and have no such message.
- [`transit_supply()`](../reference/transit_supply.md) with the default
  `by` says, in a message of class `peabiru_supply_direction`, how many
  routes of the result have trips without ‘GTFS’ `direction_id`: their
  rows hold both directions together, with about half the headway and
  twice the `vehicles` of each direction. `by = "pattern"` and
  [`transit_vehicles()`](../reference/transit_vehicles.md) tell the
  directions apart. The table does not change.

## peabiru 0.1.7

- [`allocate_budget()`](../reference/allocate_budget.md) gains
  `weights`, `tiers` and `eligible`, each the name of a column of
  `groups`: a weight per group (`"utilitarian"` multiplies the gains by
  it, `"maximin"` divides the share covered by it), a priority tier per
  group (the lowest first; within the tier the criterion decides) and
  whether the group may receive facilities at all. The result is never
  weighted and takes in every group, so that runs with and without the
  columns can be compared.
- The `groups` table of
  [`allocate_budget()`](../reference/allocate_budget.md) has a new
  column, `priority`: the order in which the groups get their first
  facility.

## peabiru 0.1.6

- [`locate_facilities()`](../reference/locate_facilities.md) gains
  `capacity`: with `model = "max_cover"`, the demand one facility can
  serve (a number, or a column of `candidates` and `existing`). A
  candidate may then open more than once, `n_facilities` counts
  facilities, and the result reports the share of each demand point that
  is served and, in `flows`, who serves whom (capacitated maximal
  covering).
- New function [`distance_matrix()`](../reference/distance_matrix.md):
  the pairs of two sets of points at most so many metres apart in a
  straight line, with no network.
  [`locate_facilities()`](../reference/locate_facilities.md) and
  [`floating_catchment()`](../reference/floating_catchment.md) take its
  result in `travel_times` (a `distance` column), for service standards
  that are distances.
- New function [`allocate_budget()`](../reference/allocate_budget.md):
  shares a budget of facilities among groups (municipalities, districts)
  from the curve of each, to cover the most demand in all or to raise
  the lowest share covered first.
- [`locate_facilities()`](../reference/locate_facilities.md) reports,
  for `"max_cover"`, an upper bound on the demand that any choice of
  `n_facilities` sites could cover (`summary$upper_bound`):
  `covered / upper_bound` is a floor on the share of the optimum that
  the solution reaches.
- [`locate_facilities()`](../reference/locate_facilities.md) gains
  `coverage`: with `model = "set_cover"`, the fewest sites that cover
  that share of the demand (partial set covering). The default, 1, is
  the model as before.
- The help and the article “Facility location” show how to get the
  coverage for every number of facilities in one call (`swap = FALSE`)
  and say that `travel_times` may hold any cost, such as a distance, in
  place of minutes.

## peabiru 0.1.5

- New function
  [`locate_facilities()`](../reference/locate_facilities.md): where to
  open new facilities among candidate sites, by maximal covering,
  location set covering, p-median or p-center, on the travel times from
  the demand points to the sites by any mode (those of
  [`travel_time_matrix()`](../reference/travel_time_matrix.md), or a
  table given in `travel_times`). Existing facilities count first. The
  models are solved by a greedy construction followed by vertex
  substitution, with no solver; the result has the new sites with what
  each adds, the potential of every candidate, the facility and travel
  time of every demand point, and a summary. See the article “Facility
  location”.
- New function
  [`floating_catchment()`](../reference/floating_catchment.md): the
  two-step floating catchment area (supply per unit of demand at each
  demand point) and its enhanced form, with any of the decay functions
  of [`accessibility()`](../reference/accessibility.md).
- Credits: the `Title` and `Description`, the README and the package
  help page now state up front that the engine is a ‘Rust’ port of
  Conveyal’s ‘R5’ routing engine and that the functions are modelled on
  those of ‘r5r’ (Ipea), from whose ‘Java’ code the fare calculator and
  parts of the trip planner are translated; the reference of ‘r5r’
  (Pereira et al., 2021) is cited; and the README says that peabiru is
  not affiliated with or endorsed by Conveyal, Ipea or the r5r team. No
  change in the code.

## peabiru 0.1.0

### Breaking changes

- The first argument of every function that takes a network is now
  `network` (it was `r5r_network`). Calls that pass the network by
  position are not affected.
- The arguments `r5r_core` (every function) and `sample_size`
  ([`isochrone()`](../reference/isochrone.md)), which were accepted with
  a warning and ignored, are gone.

### New functions

- [`trip_options()`](../reference/trip_options.md), a multi-criteria
  trip planner: for each pair, the trips not dominated on total time,
  fare, transfers and minutes on foot (any subset) at each departure
  minute of the window, merged into options, with their legs in the
  format of
  [`detailed_itineraries()`](../reference/detailed_itineraries.md).
  Exact on its trip definition, fares compared soundly for any fare
  structure, and frequency-based routes boarded at their expected times
  (no random draws).
- [`detailed_itineraries()`](../reference/detailed_itineraries.md): the
  legs of each trip with their geometry, the fastest trip or the
  alternatives (`shortest_path = FALSE`, `suboptimal_minutes`),
  `all_to_all`, `drop_geometry`, `osm_link_ids` and `output_dir`.
- Fares:
  [`setup_fare_structure()`](../reference/setup_fare_structure.md),
  [`read_fare_structure()`](../reference/read_fare_structure.md),
  [`write_fare_structure()`](../reference/write_fare_structure.md), and
  `fare_structure` and `max_fare` in
  [`travel_time_matrix()`](../reference/travel_time_matrix.md),
  [`accessibility()`](../reference/accessibility.md) and
  [`detailed_itineraries()`](../reference/detailed_itineraries.md),
  routed with the multi-criteria router (McRAPTOR);
  [`pareto_frontier()`](../reference/pareto_frontier.md).
- Network inspection: [`find_snap()`](../reference/find_snap.md),
  [`street_network_bbox()`](../reference/street_network_bbox.md),
  [`street_network_to_sf()`](../reference/street_network_to_sf.md),
  [`transit_network_to_sf()`](../reference/transit_network_to_sf.md),
  [`check_transit_availability()`](../reference/check_transit_availability.md)
  and [`get_gtfs_errors()`](../reference/get_gtfs_errors.md).

### New arguments and inputs

- Public transport by specific modes (`"BUS"`, `"RAIL"`, …), and bicycle
  or car access and egress (`mode`, `mode_egress`, `max_bike_time`,
  `max_car_time`).
- `output_dir` in the matrix functions,
  [`accessibility()`](../reference/accessibility.md) and
  [`detailed_itineraries()`](../reference/detailed_itineraries.md): one
  CSV file per origin (or pair), routed and written a slice at a time.
- Scenarios: `new_carspeeds` (by ‘OpenStreetMap’ way or by polygon),
  `carspeed_scale` and `new_lts` (by way or by line).
- Elevation: a `.tif` raster in the data directory gives walking and
  cycling slope costs (`elevation = "TOBLER"` or `"MINETTI"`), in
  EPSG:4326 or the coordinate systems used for Brazil and worldwide
  whose transform is reproduced exactly (SIRGAS 2000, SAD69, Corrego
  Alegre and their UTM zones, SIRGAS 2000 / Brazil Polyconic, WGS 84 /
  UTM, Pseudo-Mercator). Where the pixel a street point falls in depends
  on the last bits of the projection, peabiru reads the same pixel on
  every machine, with a warning; voids and values beyond +/-3276.7 m are
  stored wrapped around, with a warning.
- ‘GTFS’ feeds with missing optional columns, short times or empty dates
  are read, and so is GTFS-Flex `locations.geojson`; feeds with errors
  of priority `"HIGH"` are refused (and
  [`get_gtfs_errors()`](../reference/get_gtfs_errors.md) lists the
  errors).

### Changes

- [`isochrone()`](../reference/isochrone.md): when
  [`sf::st_make_valid()`](https://r-spatial.github.io/sf/reference/valid.html)
  with spherical geometry (s2) changes the area of a polygon by more
  than one part in 10,000 (it can, by several per cent, in polygons of
  many parts and holes), the polygons of that origin are repaired on the
  plane instead, with a warning of class `peabiru_isochrone_repair`.
  `options(peabiru.isochrone_repair = "spherical")` keeps the spherical
  repair.
- The class of the tables returned is chosen by
  `options(peabiru.output = )`, read at each call: `"tibble"` (the
  default), `"data.frame"` (what every function returned before) or
  `"data.table"` (`sf` `data.table`s for isochrone polygons,
  itineraries, street edges and transit routes; an index on `found` in
  [`find_snap()`](../reference/find_snap.md)). It applies to every
  table, `sf` results and the tables of fare structures and of
  [`trip_options()`](../reference/trip_options.md) included. ‘tibble’ is
  now imported; ‘data.table’ stays suggested.
- An `sf` of points (`origins`, `destinations`, `points`) or of scenario
  polygons or lines (`new_carspeeds`, `new_lts`) in another coordinate
  reference system than WGS 84 is reprojected with
  [`sf::st_transform()`](https://r-spatial.github.io/sf/reference/st_transform.html),
  with a message of class `peabiru_reprojected` naming the argument and
  the CRS (it was an error). An `sf` without a CRS is an error that says
  how to set it. Results stay in EPSG:4326.
- [`read_fare_structure()`](../reference/read_fare_structure.md) keeps
  the columns of a table without rows in the file (it returned a table
  without columns).
- Arguments are checked with the checks and messages of ‘checkmate’ and
  ‘cli’ (ported, without the dependencies).
- The error for exactly 200 Monte Carlo draws with fares has class
  `peabiru_200_draws`.
- Isochrone polygons follow the C++ library ‘isoband’ is built with on
  each platform, so that on each system they are the polygons ‘isoband’
  gives there.
- Street edge lengths are computed with a translation of Apache Commons
  Math’s `FastMath`, the same on every platform.
- Park-and-ride areas link to the first vertex of the street edge they
  meet.
- [`detailed_itineraries()`](../reference/detailed_itineraries.md)
  follows rides along GTFS shapes cut by `shape_dist_traveled`, and
  plans car egress through turn restrictions with two or more via ways
  in a fixed order (that of a freshly built network), with a warning
  naming the pairs whose itinerary another order would change (both were
  errors).
- [`write_fare_structure()`](../reference/write_fare_structure.md)
  deflates the archive.
- What peabiru does not do “is not supported by peabiru” (no “yet”).
- Under `R CMD check` with its limit on cores (`_R_CHECK_LIMIT_CORES_`),
  the default `n_threads = Inf` uses two threads instead of all cores.
- The reference documentation describes each function on its own terms;
  new articles on itineraries, elevation, scenarios and inspecting a
  network. The article “Compared with r5r” says what the package shares
  with r5r, what differs and how to move a script over.

## peabiru 0.0.1

- First release: [`build_network()`](../reference/build_network.md),
  [`travel_time_matrix()`](../reference/travel_time_matrix.md),
  [`accessibility()`](../reference/accessibility.md),
  [`expanded_travel_time_matrix()`](../reference/expanded_travel_time_matrix.md),
  [`arrival_travel_time_matrix()`](../reference/arrival_travel_time_matrix.md)
  and [`isochrone()`](../reference/isochrone.md).
