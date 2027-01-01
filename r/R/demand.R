#' Load a table of demand on the public transport network
#'
#' Routes the trips of a table of demand between pairs of points and adds
#' them up on what they ride: the passengers each trip pattern carries
#' between consecutive stops, the boardings, alightings and transfers at
#' each stop, totals per route, and what became of the demand of each pair.
#'
#' There are two methods. With `method = "shortest"`, the default, the
#' trips of a pair are spread evenly over the departure minutes of the
#' time window, and the trips of a minute all take the fastest trip that
#' leaves at that minute, the one [expanded_travel_time_matrix()] reports
#' for it. This is an all-or-nothing assignment per departure minute, and
#' what it leaves out matters when reading the loads:
#'
#' * vehicles have no capacity in where the demand goes: a segment is
#'   loaded with every passenger whose fastest trip rides it, however many
#'   (`capacity` reports where that exceeds what the vehicles carry,
#'   without moving anyone; with `capacity_limit = TRUE` those who do not
#'   fit are left at the stop and go on by a later vehicle or another way);
#' * travel times do not change with the loads: there is no crowding
#'   (beyond the waits of those left at a full vehicle with
#'   `capacity_limit = TRUE`);
#' * the passengers of a pair are not divided among lines that would serve
#'   them about as well. Two lines share the demand of a pair only as far as
#'   each is the fastest at some departure minute, so of two lines on the
#'   same street the loads can sit on one of them.
#'
#' A trip that takes as long by the access mode alone as by public
#' transport counts as `direct`. Of two trips by public transport that
#' arrive at the same time, the one the search of the expanded matrix keeps
#' is loaded.
#'
#' On a network with frequency-based trips ('frequencies.txt') there are no
#' random draws, so no `seed`: a vehicle of such a trip is boarded after its
#' expected wait, half a headway, as [trip_options()] and
#' [detailed_itineraries()] board it (with `exact_times`, at its next
#' departure). The wait is in `wait_time` and in `travel_time`.
#'
#' Each origin is searched once for all its destinations, so the time grows
#' with the number of origins with demand rather than with the number of
#' pairs.
#'
#' @section The load of each trip:
#' With `by_trip = TRUE` (method `"shortest"` only) the result has a fifth
#' table, `trips`: the passengers on each trip between consecutive stops,
#' to see which vehicle runs full and not only which line. A trip of the
#' timetable is one vehicle. A frequency-based trip ('frequencies.txt') is
#' a template that vehicles repeat during each period of that file, and the
#' search boards it at an expected time rather than on a given vehicle: its
#' rows are per period (`frequency_start`), all the vehicles of the period
#' that the trips of the window ride together, and the load per vehicle is
#' not known. A ride is put on the first trip of its pattern (and period)
#' that runs on the date with its times, as the ride details of
#' [detailed_itineraries()] name it. Summed over the trips, the loads are
#' those of `segments` (to about 1e-9); the other tables are the same with
#' and without `by_trip`.
#'
#' @section Sharing the demand among lines by frequency:
#' With `method = "frequency_share"` the service of the time window is read
#' as lines with frequencies, and a traveller follows a strategy instead of
#' a trip (Spiess and Florian, 1989):
#'
#' * each trip pattern with departures in the time window is a line. Its
#'   frequency is the number of its trips that leave their first stop in
#'   the window (as [transit_supply()] counts them) over the length of the
#'   window, and its times between stops are the means of those of these
#'   trips. A trip of 'frequencies.txt' counts, for each of its periods,
#'   the part of the period inside the window over its headway. A pattern
#'   without departures in the window is not there;
#' * at a stop, a traveller boards the first vehicle to come of a set of
#'   attractive lines: the set that makes the expected time to the
#'   destination least. The line with the shortest time from the stop is
#'   always in it; another is when riding it takes less than the expected
#'   time, wait included, of the better ones together. The wait is 60 s,
#'   as at every boarding of the other method, plus `wait_factor` times the
#'   headway of the lines of the set together; with the default 0.5, half
#'   of it, the wait with which the other method boards a frequency-based
#'   trip. The passengers at the stop are shared among the lines of the set
#'   in proportion to their frequencies;
#' * the streets are those of the other method, within the same limits:
#'   `mode` from the origin to one stop (the one of least expected time),
#'   a walk from a stop to another between two rides, `mode_egress` from
#'   the last stop, and at most `max_rides` rides;
#' * all the trips of a pair follow one strategy, so a pair is `assigned`
#'   whole, or `direct` when the access mode all the way takes no longer
#'   than the expected time of the best strategy, or `unassigned` when
#'   neither is within `max_trip_duration`, which limits the expected time.
#'   The times and rides of `pairs` are the expected values of the
#'   strategy.
#'
#' Each destination is worked out once for all its origins, so with this
#' method the time grows with the number of destinations with demand.
#'
#' The departure times within the window play no part, only how many
#' departures there are. `"shortest"` suits a service with few departures,
#' which travellers look up before leaving, and transfers that are timed:
#' it loads each departure minute on the trip the timetable gives.
#' `"frequency_share"` suits frequent lines that run in parallel, where
#' travellers go to the stop and take what comes first: it shares the
#' demand among them, where `"shortest"` shares it only as far as each line
#' is the fastest at some minute. A line with two departures in an hour is
#' for it a line every 30 minutes, and a connection that the timetable
#' holds is a wait of half a headway like any other. Neither method moves
#' passengers for crowding; only `capacity_limit = TRUE` (method
#' `"shortest"`) moves those who do not fit in a vehicle.
#'
#' @section Load against capacity:
#' With `capacity`, where the demand goes does not change: the loads are
#' what travellers would choose with room for all, and a `load_factor`
#' above 1 says where they would not fit. Nobody is left at the stop, sent
#' to another line or slowed down (unless `capacity_limit = TRUE`, below).
#' The capacity of a row is the vehicle
#' capacity times the vehicles the load is spread over:
#'
#' * with `method = "shortest"`, on a segment, the vehicles of the pattern
#'   that leave its first stop between the first and the last vehicle with
#'   passengers there, those in between without passengers included. A row
#'   of `trips` of the timetable is one vehicle. The vehicles of a period
#'   of a frequency-based trip are one per headway from the start of the
#'   period, and a passenger boarded at an expected time is on the vehicle
#'   of the headway its departure falls in: the period counts its vehicles
#'   from the first to the last with passengers there, those in between
#'   included, a whole number (the same with `capacity_limit = TRUE`). With
#'   `capacity` the trips are followed as with
#'   `by_trip = TRUE`, which takes a little more time and memory;
#' * with `method = "frequency_share"`, on every segment of a pattern, its
#'   departures in the window as its frequency counts them.
#'
#' A segment whose vehicles include one without a capacity has the columns
#' `NA`, never zero.
#'
#' @section Capacity as a limit:
#' With `capacity_limit = TRUE` (method `"shortest"`) a vehicle takes no
#' more than its capacity, and the others are left at the stop:
#'
#' * the trips are first loaded as without the limit. The vehicles are then
#'   followed in time order: at each departure from a stop, the passengers
#'   on board keep their places, and the room left goes to those who want
#'   to board in the order they reached the stop; those who reached it at
#'   the same time share it in proportion to their number;
#' * those left behind go on from that stop at that time by the fastest
#'   trip the timetable then offers, never on a vehicle that refused them:
#'   a later vehicle of the same line, another line (a walk to another stop
#'   included), or a walk to the destination; at most `max_rides` vehicles
#'   in the whole trip. They do not foresee crowding, and can be refused
#'   again. Those who cannot arrive within `max_trip_duration` of their
#'   departure are `not_served` (the rides they made stay in the loads);
#' * a trip of the timetable is one vehicle. The vehicles of a period of a
#'   frequency-based trip are counted one per headway from the start of the
#'   period, and a passenger boarded at an expected time is on the vehicle
#'   of the headway its departure falls in; there a boarding is decided at
#'   its own time, when the vehicle has room on every segment of the ride,
#'   and the next vehicle of the line comes a headway later, the vehicles
#'   `capacity` counts;
#' * vehicles without a capacity take everyone.
#'
#' Every boarding comes after the moment it is decided, so one pass in time
#' order gives the result: it does not depend on `n_threads`. When nobody is
#' refused, the tables are those without the limit with the new columns at
#' 0. Otherwise they are added up again one departure
#' minute at a time, so the loads of the pairs never refused can differ from
#' those without the limit in the last digits. The time grows with the
#' travellers refused, each of whom is routed again (those refused at the
#' same stop and time together).
#'
#' @references
#' Spiess, H. and Florian, M. (1989). Optimal strategies: a new assignment
#' model for transit networks. *Transportation Research Part B:
#' Methodological*, 23(2), 83-102. \doi{10.1016/0191-2615(89)90034-9}
#'
#' @inheritParams travel_time_matrix
#' @param demand A `data.frame`, the demand, one row per pair: `from_id`
#'   and `to_id` (ids of `origins` and of `destinations`) and `trips`, the
#'   trips of the pair that leave during the time window. Trips can be
#'   fractional and cannot be negative or missing; a pair with 0 trips is
#'   not routed. An id that is not among the points and a pair that is
#'   there more than once are errors.
#' @param origins,destinations Points, as in [travel_time_matrix()]: a
#'   `data.frame` with columns `id`, `lon` and `lat`, or a `POINT sf` with
#'   an `id` column. They can be the same table. Points without demand cost
#'   nothing; the demand of a point with missing coordinates is unassigned.
#' @param method A string, how the trips are chosen: `"shortest"` (the
#'   default), the fastest trip of each departure minute by the timetable,
#'   or `"frequency_share"`, the strategy of least expected time on the
#'   lines of the window, the demand shared among the attractive lines of
#'   each stop by frequency (see the section below).
#' @param max_rides An integer, the maximum number of public transport
#'   rides. Defaults to 3. At most 8 with `method = "frequency_share"`.
#' @param wait_factor A number, for `method = "frequency_share"`: the
#'   expected wait for the first vehicle of lines that together pass every
#'   `h` minutes is `wait_factor * h` (after the 60 s of every boarding).
#'   The default 0.5 is that of vehicles evenly spaced and travellers who
#'   reach the stop at any moment; 1 is that of vehicles that come at
#'   random. It must be positive, and any value but 0.5 is an error with
#'   `method = "shortest"`, which reads the waits from the timetable.
#' @param by_trip A logical. Whether to add the table `trips`, the load of
#'   each trip (see the section "The load of each trip"). Defaults to
#'   `FALSE`; `TRUE` is an error with `method = "frequency_share"`, which
#'   shares the passengers of a stop among lines by their frequencies and
#'   puts none on a given trip.
#' @param capacity The passengers a vehicle carries, to report the load
#'   against it (see the section "Load against capacity"): one positive
#'   number for every route, or a `data.frame` with `capacity` and, on each
#'   row, either `route_id` (with `direction_id` 0 or 1, or `NA` for both
#'   directions) or `mode` (`"BUS"`, `"SUBWAY"`, `"RAIL"`, `"TRAM"`,
#'   `"FERRY"`, `"CABLE_CAR"`, `"GONDOLA"`, `"FUNICULAR"`; upper or lower
#'   case). A row of a route and direction comes before one of the route,
#'   which comes before one of its mode. A `route_id` that is not a route of
#'   the network, a capacity that is not a positive number and a key that is
#'   in the table twice are errors. `NULL`, the default, adds nothing and
#'   changes nothing.
#' @param capacity_limit A logical. Whether `capacity` is a limit (see the
#'   section "Capacity as a limit"): a traveller who does not fit in a
#'   vehicle is left at the stop and waits for a later vehicle or goes
#'   another way. Defaults to `FALSE`; `TRUE` needs `capacity` and is an
#'   error with `method = "frequency_share"`, which puts no passenger on a
#'   given vehicle.
#' @param mode A character vector, public transport and the street mode
#'   that reaches it (see the section "Transport modes" of
#'   [travel_time_matrix()]). Defaults to `c("WALK", "TRANSIT")`; a street
#'   mode alone is an error.
#' @param departure_datetime A POSIXct, the start of the time window (see
#'   the section "Date and time" of [travel_time_matrix()]).
#' @param time_window An integer, the minutes of departures, from
#'   `departure_datetime` on, over which the trips of each pair are spread.
#'   Defaults to 60.
#' @param n_threads The number of threads; `Inf` (the default) uses all cores
#'   (two under `R CMD check` when it limits the cores). The tables do not
#'   depend on it.
#'
#' @return A named list of four tables (five with `by_trip = TRUE`).
#'   Passengers are in the unit of `trips` (trips in the time window), as
#'   doubles:
#'
#'   * `segments`, one row per trip pattern and pair of consecutive stops of
#'     it with passengers, by pattern and position: `pattern` and
#'     `stop_sequence` (the pattern and the position in it of the stop the
#'     segment starts at, as in the table `pattern_stops` of
#'     [transit_patterns()]; the segment ends at the next stop), `route_id`,
#'     `direction_id`, `from_stop_id` and `to_stop_id` (`feed_id:stop_id`)
#'     and `load`, the passengers on board between the two stops, all the
#'     departures of the window together.
#'   * `stops`, one row per stop where someone boards or alights, in the
#'     order of the stops of the network: `stop_id` (`feed_id:stop_id`),
#'     `boardings`, `alightings`, `transfers_in` (the boardings that follow
#'     another ride, at this stop or after a walk from another) and
#'     `first_boardings` (the boardings of the first ride of a trip).
#'   * `routes`, one row per route and direction with boardings, routes in
#'     the order of the network: `route_id`, `direction_id`, `boardings`,
#'     `passenger_km` (each load times the length of its segment, from
#'     `shape_dist` of `pattern_stops`; `NA` when a pattern with passengers
#'     has no `shape_dist`), `passenger_hours` (passengers times the hours
#'     they ride), `max_load` (the largest load between two consecutive
#'     stops, the patterns of the route and direction added up where they
#'     run between the same two stops) and `max_load_from_stop_id` and
#'     `max_load_to_stop_id`, the two stops of it.
#'   * `pairs`, one row per row of `demand`, in its order: `from_id`,
#'     `to_id`, `trips`, `assigned` (the trips loaded on public transport),
#'     `direct` (the trips of the departure minutes whose fastest trip rides
#'     no vehicle: the access mode all the way; they load nothing),
#'     `unassigned` (the trips of the minutes without a trip within the
#'     limits), and, as means over the assigned trips, in minutes,
#'     `travel_time` (door to door), `rides` (vehicles boarded), `wait_time`
#'     (at stops, the first boarding included), `walk_time` (on the streets:
#'     to the first stop, between stops and from the last one) and
#'     `ride_time` (in vehicles). The five are `NA` where nothing is
#'     assigned, and `travel_time` is the sum of the last three. With
#'     `method = "frequency_share"` all the trips of a pair are in one of
#'     `assigned`, `direct` and `unassigned`, and the five are the expected
#'     values of the strategy of the pair.
#'   * `trips`, with `by_trip = TRUE`: one row per trip and pair of
#'     consecutive stops of its pattern with passengers, by pattern, trip
#'     (in the order of the table `trips` of [transit_patterns()]), period
#'     and position: `pattern`, `route_id`, `direction_id` (of the trip),
#'     `trip_id` (as in [transit_patterns()]: a trip is named by `pattern`
#'     and `trip_id` together), `frequency_start` (for a frequency-based
#'     trip, the start of the period in seconds after midnight, as `start`
#'     in the table `frequencies` of [transit_patterns()]; `NA` for a trip
#'     of the timetable), `stop_sequence`, `from_stop_id`, `to_stop_id`,
#'     `departure` (when the trip leaves `from_stop_id`, as `departure` in
#'     the table `stop_times` of [transit_patterns()]: seconds after
#'     midnight of the service day or, for a frequency-based trip, after the
#'     start of each vehicle) and `load`, the passengers on board between
#'     the two stops (on all the vehicles of the period together, for a
#'     frequency-based trip).
#'
#'   With `capacity`, `segments` and `trips` end with `capacity` (the
#'   passengers that the vehicles carrying the load can carry) and
#'   `load_factor` (`load / capacity`), and `routes` with `max_load_factor`
#'   (the largest, over the pairs of consecutive stops of the route and
#'   direction, of the load of its patterns there over their capacity
#'   there), `max_load_factor_from_stop_id` and
#'   `max_load_factor_to_stop_id`. They are `NA` for a route without a
#'   capacity. `stops`, `pairs` and the other columns do not change.
#'
#'   With `capacity_limit = TRUE` the loads are those that fit, and
#'   `segments`, `stops`, `routes` and `trips` end with `denied_boardings`,
#'   the boardings refused for lack of room (at the first stop of the
#'   segment, at the stop, by the vehicles of the route, by the trip; a
#'   traveller refused twice counts twice), and `denied_travellers`, the
#'   travellers refused there, each counted once however many vehicles
#'   refused it (at most `denied_boardings`; a traveller refused at two
#'   stops counts at both stops, and once in `pairs`), and `pairs` with `denied` (the
#'   trips refused at least once), `not_served` (those that then could not
#'   arrive within `max_trip_duration`, part of `assigned`) and
#'   `extra_time` (the mean minutes the trips served took beyond their trip
#'   without the limit). The five times of `pairs` are then means over the
#'   trips served, as travelled.
#'
#'   The tables add up: for each pair, `assigned + direct + unassigned` is
#'   its `trips`; the `first_boardings` of all stops are the `assigned` of
#'   all pairs; the boardings of the stops, of the routes and the alightings
#'   have the same total; and along a pattern the load after a stop is the
#'   load before it plus the passengers who board that pattern there less
#'   those who alight. Sums of floating-point numbers, they hold to about
#'   1e-9 of the totals. `pattern`, `stop_sequence`, `direction_id`,
#'   `frequency_start` and `departure` are integers.
#'
#'   `r doc_output_class()`
#' @seealso [transit_patterns()] for the stops of each pattern, to which
#'   the loads join by `pattern` and `stop_sequence`; [transit_supply()] for
#'   the departures of each route in a period.
#' @family routing functions
#' @export
#' @examples
#' data_path <- system.file("extdata/spo", package = "peabiru")
#' network <- build_network(data_path, n_threads = 2)
#' points <- read.csv(file.path(data_path, "spo_points.csv"))
#'
#' # 10 trips from each of the first 13 points to each of the other 14
#' demand <- expand.grid(from_id = points$id[1:13], to_id = points$id[14:27],
#'                       stringsAsFactors = FALSE)
#' demand$trips <- 10
#'
#' loads <- assign_demand(
#'   network, demand, points, points,
#'   departure_datetime = as.POSIXct("2019-05-13 14:00:00",
#'                                   tz = "America/Sao_Paulo"),
#'   time_window = 30,
#'   n_threads = 2
#' )
#' colSums(loads$pairs[, c("trips", "assigned", "direct", "unassigned")])
#' head(loads$routes)
#'
#' # the load along the pattern with most passengers, stop by stop
#' busiest <- loads$segments$pattern[which.max(loads$segments$load)]
#' stops <- transit_patterns(network)$pattern_stops
#' line <- merge(stops[stops$pattern == busiest, ],
#'               loads$segments[, c("pattern", "stop_sequence", "load")],
#'               all.x = TRUE)
#' line <- line[order(line$stop_sequence), c("stop_sequence", "stop_id", "load")]
#' line[!is.na(line$load), ]
#'
#' # the same demand shared among the attractive lines by frequency
#' shared <- assign_demand(
#'   network, demand, points, points,
#'   method = "frequency_share",
#'   departure_datetime = as.POSIXct("2019-05-13 14:00:00",
#'                                   tz = "America/Sao_Paulo"),
#'   time_window = 30,
#'   n_threads = 2
#' )
#' c(shortest = sum(loads$routes$boardings),
#'   frequency_share = sum(shared$routes$boardings))
#'
#' # the load of each trip: the five fullest trips between two stops
#' by_trip <- assign_demand(
#'   network, demand, points, points,
#'   departure_datetime = as.POSIXct("2019-05-13 14:00:00",
#'                                   tz = "America/Sao_Paulo"),
#'   time_window = 30,
#'   by_trip = TRUE,
#'   n_threads = 2
#' )
#' trips <- by_trip$trips
#' head(trips[order(-trips$load), c("route_id", "trip_id", "frequency_start",
#'                                  "from_stop_id", "to_stop_id", "load")], 5)
#'
#' # the load against the capacity: 1200 passengers a train, 80 a bus;
#' # the routes whose fullest stretch is fullest first
#' capacity <- data.frame(mode = c("SUBWAY", "BUS"), capacity = c(1200, 80))
#' loaded <- assign_demand(
#'   network, demand, points, points,
#'   departure_datetime = as.POSIXct("2019-05-13 14:00:00",
#'                                   tz = "America/Sao_Paulo"),
#'   time_window = 30,
#'   capacity = capacity,
#'   n_threads = 2
#' )
#' routes <- loaded$routes
#' routes[order(-routes$max_load_factor),
#'        c("route_id", "direction_id", "max_load", "max_load_factor")]
#'
#' # the capacity as a limit, on vehicles small enough to fill up (30 a
#' # train, 10 a bus): where travellers were left behind, and the extra
#' # minutes of the pairs refused
#' small <- data.frame(mode = c("SUBWAY", "BUS"), capacity = c(30, 10))
#' limited <- assign_demand(
#'   network, demand, points, points,
#'   departure_datetime = as.POSIXct("2019-05-13 14:00:00",
#'                                   tz = "America/Sao_Paulo"),
#'   time_window = 30,
#'   capacity = small,
#'   capacity_limit = TRUE,
#'   n_threads = 2
#' )
#' st <- limited$stops
#' head(st[order(-st$denied_boardings, st$stop_id),
#'         c("stop_id", "boardings", "denied_boardings",
#'           "denied_travellers")], 5)
#' summary(limited$pairs$extra_time[limited$pairs$denied > 0])
assign_demand <- function(network,
                          demand,
                          origins,
                          destinations,
                          method = "shortest",
                          mode = c("WALK", "TRANSIT"),
                          mode_egress = "WALK",
                          departure_datetime = NULL,
                          time_window = 60L,
                          max_walk_time = Inf,
                          max_bike_time = Inf,
                          max_car_time = Inf,
                          max_trip_duration = 120L,
                          walk_speed = 3.6,
                          bike_speed = 12,
                          max_rides = 3,
                          max_lts = 2,
                          n_threads = Inf,
                          verbose = FALSE,
                          progress = TRUE,
                          wait_factor = 0.5,
                          by_trip = FALSE,
                          capacity = NULL,
                          capacity_limit = FALSE) {
  kind <- output_class()
  origins <- assign_points_input(origins, "origins")
  destinations <- assign_points_input(destinations, "destinations")
  if (anyNA(destinations$id)) {
    stop("'destinations$id' cannot be missing.", call. = FALSE)
  }
  assert_string(method, "method")
  if (!method %in% c("shortest", "frequency_share")) {
    stop("'method' must be \"shortest\" or \"frequency_share\", not \"",
         method, "\".", call. = FALSE)
  }
  cm_assert(check_number(wait_factor, finite = TRUE), "wait_factor")
  if (wait_factor <= 0) {
    fail_assert("wait_factor", "Must be a positive number")
  }
  if (method == "shortest" && wait_factor != 0.5) {
    stop("'wait_factor' is an argument of method = \"frequency_share\": with ",
         "method = \"shortest\" the waits are those of the timetable. Leave it ",
         "at 0.5.", call. = FALSE)
  }
  assert_flag(by_trip, "by_trip")
  if (method == "frequency_share" && by_trip) {
    stop("'by_trip' is an argument of method = \"shortest\": with method = ",
         "\"frequency_share\" the passengers of a stop are shared among lines by ",
         "their frequencies, and no passenger is on a given trip.", call. = FALSE)
  }
  cap <- capacity_input(capacity)
  assert_flag(capacity_limit, "capacity_limit")
  if (method == "frequency_share" && capacity_limit) {
    stop("'capacity_limit' is an argument of method = \"shortest\": with method = ",
         "\"frequency_share\" the passengers of a stop are shared among lines by ",
         "their frequencies, and no passenger is on a given vehicle.", call. = FALSE)
  }
  if (capacity_limit && is.null(capacity)) {
    stop("'capacity_limit' limits the loads to the capacity of the vehicles: give ",
         "'capacity'.", call. = FALSE)
  }
  dem <- demand_input(demand, origins, destinations)
  mode_list <- assign_mode(mode, mode_egress)
  if (!mode_list$transit) {
    unsupported(paste0(
      "An assignment by ", mode_list$direct_modes, " alone (the demand is ",
      "loaded on public transport: add \"TRANSIT\" to 'mode')"
    ))
  }
  departure <- assign_departure(departure_datetime, mode_list)

  assert_network(network)
  check_transit_availability_on_date(network, departure)

  max_walk_time <- assign_max_street_time(max_walk_time, walk_speed, max_trip_duration, "walk")
  max_bike_time <- assign_max_street_time(max_bike_time, bike_speed, max_trip_duration, "bike")
  max_car_time <- assign_max_street_time(max_car_time, NULL, max_trip_duration, "car")
  max_trip_duration <- assign_max_trip_duration(
    max_trip_duration, mode_list, max_walk_time, max_bike_time, max_car_time
  )
  time_window <- assert_count(time_window, "time_window", positive = TRUE)
  check_speed(walk_speed, "walk")
  check_speed(bike_speed, "bike")
  max_rides <- assert_count(max_rides, "max_rides", positive = TRUE)
  if (method == "frequency_share" && max_rides > 8) {
    stop("'max_rides' must be at most 8 with method = \"frequency_share\", not ",
         max_rides, ".", call. = FALSE)
  }
  max_lts <- check_max_lts(max_lts)
  threads <- assign_n_threads(n_threads)
  check_messages(verbose, progress)

  res <- raise_if_stopped(rs_assign_demand(
    network$ptr, origins$lat, origins$lon, destinations$lat, destinations$lon,
    dem$from, dem$to, dem$trips, method,
    mode_list$access_mode, mode_list$transit_mode, mode_list$egress_mode,
    departure$yyyymmdd, departure$seconds, time_window,
    max_walk_time, max_bike_time, max_car_time, max_trip_duration,
    as.double(walk_speed), as.double(bike_speed), max_rides,
    max_lts, threads, as.double(wait_factor), isTRUE(by_trip),
    cap$capacity, cap$route_id, cap$direction_id, cap$mode, cap$value,
    isTRUE(capacity_limit)
  ))
  p <- res$pairs
  res$pairs <- c(
    list(from_id = origins$id[p$from], to_id = destinations$id[p$to]),
    p[setdiff(names(p), c("from", "to"))]
  )
  out <- lapply(res, new_df)
  as_output_list(out, kind, names(out))
}

# The demand checked: the rows of the origins and of the destinations of
# each pair, and its trips.
demand_input <- function(demand, origins, destinations) {
  if (!inherits(demand, "data.frame")) {
    stop("'demand' must be a 'data.frame'.", call. = FALSE)
  }
  demand <- as.data.frame(demand)
  cm_assert(check_names(names(demand), must.include = c("from_id", "to_id", "trips")),
            "demand")
  cm_assert(check_numeric(demand$trips), "demand$trips")
  trips <- as.double(demand$trips)
  bad <- !is.finite(trips) | trips < 0
  if (any(bad)) {
    fail_assert("demand$trips", paste0(
      "Must be finite numbers that are not negative; row ", which(bad)[1L], " is not"
    ))
  }
  rows <- function(column, points, what) {
    ids <- demand[[column]]
    if (anyNA(ids)) {
      fail_assert(paste0("demand$", column), "Contains missing values")
    }
    ids <- as.character(ids)
    at <- match(ids, points$id)
    if (anyNA(at)) {
      unknown <- unique(ids[is.na(at)])
      shown <- cli_val(utils::head(unknown, 5L))
      if (length(unknown) > 5L) {
        shown <- paste0(shown, " and ", length(unknown) - 5L, " more")
      }
      stop("'demand$", column, "' has ", length(unknown), " id(s) that are not in '",
           what, "$id': ", shown, ".", call. = FALSE)
    }
    at
  }
  from <- rows("from_id", origins, "origins")
  to <- rows("to_id", destinations, "destinations")
  # a pair as one number: exact in a double for any table that fits in memory
  dup <- duplicated((from - 1) * nrow(destinations) + to)
  if (any(dup)) {
    k <- which(dup)[1L]
    stop("'demand' must have each pair of 'from_id' and 'to_id' once: \"",
         origins$id[from[k]], "\" to \"", destinations$id[to[k]],
         "\" is there more than once (row ", k, "). Add the trips of the pair up first.",
         call. = FALSE)
  }
  list(from = as.integer(from), to = as.integer(to), trips = trips)
}

# The capacity of the vehicles checked, as the engine takes it: one number
# (NaN for none) and the columns of a table (route_id, "" in the rows of a
# mode; direction_id, -1 for both directions; mode, "" in the rows of a
# route; value).
capacity_input <- function(capacity) {
  out <- list(capacity = NaN, route_id = character(0), direction_id = integer(0),
              mode = character(0), value = double(0))
  if (is.null(capacity)) {
    return(out)
  }
  shape <- "Must be a positive number or a data.frame of capacities"
  if (!inherits(capacity, "data.frame")) {
    if (!is.numeric(capacity) || length(capacity) != 1L) {
      fail_assert("capacity", shape)
    }
    if (!(is.finite(capacity) && capacity > 0)) {
      fail_assert("capacity", "Must be a positive finite number")
    }
    out$capacity <- as.double(capacity)
    return(out)
  }
  capacity <- as.data.frame(capacity)
  cols <- names(capacity)
  allowed <- c("route_id", "direction_id", "mode", "capacity")
  extra <- setdiff(cols, allowed)
  if (length(extra)) {
    fail_assert("capacity", paste0(
      "Names must be a subset of {'route_id','direction_id','mode','capacity'}, ",
      "but has extra elements {", paste0("'", extra, "'", collapse = ","), "}"
    ))
  }
  if (!("capacity" %in% cols) || !any(c("route_id", "mode") %in% cols)) {
    fail_assert("capacity", "Names must include 'capacity' and one of {'route_id','mode'}")
  }
  n <- nrow(capacity)
  if (n == 0L) {
    fail_assert("capacity", "Must have at least 1 row")
  }
  if (!is.numeric(capacity$capacity)) {
    fail_assert("capacity$capacity", "Must be of type 'numeric'")
  }
  value <- as.double(capacity$capacity)
  bad <- !is.finite(value) | value <= 0
  if (any(bad)) {
    fail_assert("capacity$capacity", paste0(
      "Must be positive finite numbers; row ", which(bad)[1L], " is not"
    ))
  }
  texts <- function(name) {
    if (!(name %in% cols)) {
      return(rep(NA_character_, n))
    }
    v <- as.character(capacity[[name]])
    empty <- which(!is.na(v) & v == "")
    if (length(empty)) {
      fail_assert(paste0("capacity$", name),
                  paste0("Must not be empty strings; row ", empty[1L], " is"))
    }
    v
  }
  route_id <- texts("route_id")
  mode <- toupper(texts("mode"))
  modes <- c("TRAM", "SUBWAY", "RAIL", "BUS", "FERRY", "CABLE_CAR", "GONDOLA",
             "FUNICULAR")
  bad <- which(!is.na(mode) & !(mode %in% modes))
  if (length(bad)) {
    fail_assert("capacity$mode", paste0(
      "Must be a public transport mode (", paste(modes, collapse = ", "),
      "); row ", bad[1L], " is '", mode[bad[1L]], "'"
    ))
  }
  direction_id <- rep(-1L, n)
  if ("direction_id" %in% cols) {
    d <- capacity$direction_id
    if (!(is.numeric(d) || all(is.na(d))) || is.logical(d) && !all(is.na(d))) {
      fail_assert("capacity$direction_id", "Must be of type 'numeric'")
    }
    d <- as.double(d)
    bad <- which(!is.na(d) & !(d %in% c(0, 1)))
    if (length(bad)) {
      fail_assert("capacity$direction_id",
                  paste0("Must be 0, 1 or missing; row ", bad[1L], " is not"))
    }
    direction_id[!is.na(d)] <- as.integer(d[!is.na(d)])
  }
  both <- !is.na(route_id) & !is.na(mode)
  neither <- is.na(route_id) & is.na(mode)
  if (any(both | neither)) {
    k <- which(both | neither)[1L]
    stop("Each row of 'capacity' must have a route_id or a mode, one of the two; row ",
         k, " has ", if (both[k]) "both" else "neither", ".", call. = FALSE)
  }
  bad <- which(!is.na(mode) & direction_id >= 0L)
  if (length(bad)) {
    stop("A row of a mode in 'capacity' is for both directions: leave 'direction_id' ",
         "missing in row ", bad[1L], ".", call. = FALSE)
  }
  key <- ifelse(is.na(route_id), paste0("mode\r", mode),
                paste0("route\r", route_id, "\r", direction_id))
  dup <- duplicated(key)
  if (any(dup)) {
    stop("'capacity' must have each route_id and direction_id once, and each mode ",
         "once: row ", which(dup)[1L], " repeats an earlier row.", call. = FALSE)
  }
  out$route_id <- ifelse(is.na(route_id), "", route_id)
  out$direction_id <- direction_id
  out$mode <- ifelse(is.na(mode), "", mode)
  out$value <- value
  out
}
