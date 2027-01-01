#' Detailed itineraries between origin-destination pairs
#'
#' The itinerary of each trip between pairs of origins and destinations:
#' its legs (walking, cycling, driving and each ride), with their duration,
#' waiting time, distance, route and geometry: the direct trip by the street
#' mode and, with public transport, the fastest trip over the departure
#' window (`shortest_path = TRUE`) or, with `shortest_path = FALSE`, the
#' alternatives the multi-criteria router (McRAPTOR) finds over
#' `time_window` sampled departure times, one per sequence of routes (the
#' fastest of each), up to `suboptimal_minutes` slower than the best. A
#' pair's options are ordered by the trip by the street mode alone
#' first, then by the number of legs, then by duration, so the first option
#' is not the fastest when a trip with fewer legs (or the street trip) is
#' slower: on Porto Alegre with `suboptimal_minutes = 10`, a pair had 102
#' options, the first of 60.4 minutes and the fastest of 53.3. With a
#' `fare_structure` the trips are routed with fares (and only those within
#' `max_fare` kept), and the result gets `total_fare` and `cumulative_fare`
#' columns.
#'
#' A point away from the streets is reached on foot (at `walk_speed`,
#' whatever the mode) from where it meets the nearest street, at both ends
#' of a trip: the duration and distance of the trip by the street mode
#' alone count the walk from the origin to the street and from the street
#' to the destination, so that on foot it takes the time of
#' [travel_time_matrix()] (which gives whole minutes, rounded down); a
#' public transport trip counts them in its first and last legs. The lines
#' run along the streets. By car, the trip by the street mode alone takes
#' the fastest route: the time of [travel_time_matrix()] but for the turn
#' from the last street onto the destination's street segment, which the
#' itinerary counts and the matrix does not (up to 1.5 minutes).
#' Between two points on the same street segment the trip by the street mode
#' goes straight along the segment when the mode may travel it in that
#' direction and that is faster than going to an end of the segment and back
#' (a bicycle is walked along a segment it may not ride), as the matrices do;
#' its line is then the piece of the segment between the two points.
#'
#' @section Frequency-based trips:
#' On a network whose 'GTFS' has frequency-based trips (`frequencies.txt`),
#' public transport itineraries are routed with expected waits and no
#' random draws, by the search of [trip_options()]. A vehicle of a
#' frequency-based trip is boarded at its expected time: a minute (the
#' minimum time to board, as for any ride) plus half the headway after the
#' traveller reaches the stop, or half a headway after the start of the
#' period if that is later, as long as that is within the period. Where
#' `exact_times` is 1 the departures are scheduled ones (`start_time`,
#' `start_time + headway_secs`, ... before `end_time`), boarded as those of
#' any scheduled trip. With `shortest_path = TRUE` the itinerary is the
#' fastest option of [trip_options()] on total time over the departure
#' minutes of `time_window` (within `max_fare` with a `fare_structure`);
#' with `shortest_path = FALSE` the alternatives are the trip by the street
#' mode alone and the fastest trip of each departure minute (with a
#' `fare_structure`, the trips of each minute not dominated on time and
#' fare), one per sequence of routes, and `suboptimal_minutes` must be 0
#' (no trip slower than the best of its minute is kept). Turn
#' restrictions are read as 'OpenStreetMap' states them, so the warning of
#' the next section does not apply.
#'
#' The result is the same on every call and has one more column,
#' `expected_wait`, after `wait`: `TRUE` for a ride boarded at an expected
#' time, whose `wait` is that expected wait and whose start is not a
#' timetabled departure, and `FALSE` for every other leg. With
#' `ride_details`, the `trip_id` of such a ride is the trip of
#' `frequencies.txt` that gives its times. A message of class
#' `peabiru_expected_wait` says once per call that the waits are expected
#' ones (`suppressMessages()` silences it). Itineraries without public
#' transport are the same on any network, and have no such column.
#'
#' @section Egress by car and turn restrictions:
#' With `mode_egress = "CAR"`, the egress is searched backwards from the
#' destination, and a turn restriction with two or more via ways can be
#' read in either order of those ways. peabiru fixes the order: every pair
#' gets the itinerary of a freshly built network routing that pair alone,
#' whatever the other pairs, the threads or the earlier calls, and a
#' warning, once per call, names the pairs whose itineraries the other
#' order of those via ways would change (on Porto Alegre, about 1 pair in
#' 200).
#'
#' @section Avoiding tolls, ferries and unpaved streets:
#' On a network built with `build_network(road_features = TRUE)`, `avoid` keeps
#' the trips by car off any of `"toll"`, `"ferry"` and `"unpaved"`. It is a ban, however
#' much longer the way is, with three exceptions:
#'
#' * the streets that the two points are on may have any of them;
#' * a point may have nothing else around it, as a farm on an unpaved road
#'   has: the car then takes the fastest way out to the rest of the streets, and
#'   the ban holds from there on. The same goes, backwards, for a destination.
#'   Those ways take no ferry that is to be avoided;
#' * when there is still no trip within the time limits, as few of them as
#'   possible are given up, tolls before ferries and ferries before unpaved
#'   streets. `not_avoided` says which.
#'
#' It goes with `mode = "CAR"` alone: with another mode, or with public
#' transport, it is an error.
#'
#' @inheritParams travel_time_matrix
#' @param suboptimal_minutes An integer, 0 (the default): with
#'   `shortest_path = FALSE`, how many minutes slower than the best an
#'   alternative may be. It must be 0 with `shortest_path = TRUE`, with a
#'   `fare_structure`, and with public transport on a network with
#'   frequency-based trips.
#' @param shortest_path A logical. Whether to return only the fastest
#'   itinerary (`TRUE`, the default).
#' @param all_to_all A logical. Whether to route from every origin to
#'   every destination (`TRUE`) or pair them row by row (`FALSE`, the
#'   default; a single origin or destination is repeated to match the
#'   other).
#' @param drop_geometry A logical. Whether to leave the geometry out and
#'   return a table without it.
#' @param osm_link_ids A logical. Whether to add the columns
#'   `osm_id_list` (the OpenStreetMap way ids of a street leg's edges),
#'   `edge_id_list` (the indices of the street network's edges, as
#'   [street_network_to_sf()] numbers them), both as `"[id1, id2, ...]"` and
#'   `"[]"` for rides, and `board_stop_id`, `alight_stop_id` (a ride's stops,
#'   `"<feed>:<stop_id>"`; empty for street legs). Consecutive
#'   edges on a roundabout give only their first ids, and connectors none.
#'   [street_edges()] gives the names of the streets of an `edge_id_list`.
#'   Needs `drop_geometry = FALSE`. Defaults to `FALSE`.
#' @param ride_details A logical. Whether to add, after `route`, what each
#'   ride was made on: `trip_id` (the 'GTFS' trip of the vehicle), `pattern`
#'   (its trip pattern, as [transit_patterns()] numbers them),
#'   `direction_id` (the trip's, 0 or 1), `board_stop_id`, `alight_stop_id`
#'   (`"<feed>:<stop_id>"`, as in [transit_network_to_sf()] and
#'   [transit_patterns()]), and `board_stop_sequence`,
#'   `alight_stop_sequence` (the positions of the two stops in the
#'   pattern, from 1). All are `NA` on street legs; `direction_id` is `NA`
#'   when the trip has none. It needs no geometry (it works with
#'   `drop_geometry = TRUE` and with `output_dir`), and with
#'   `osm_link_ids = TRUE` as well the two stop columns appear once, with
#'   `osm_id_list` and `edge_id_list` after the seven. Defaults to `FALSE`.
#'   See "The stops a ride passes".
#' @param avoid A character vector, what the trips by car keep off: any of
#'   `"toll"`, `"ferry"` and `"unpaved"`, or `NULL` (the default) for nothing. It
#'   needs `mode = "CAR"` and a network built with
#'   `build_network(road_features = TRUE)`; anything else is an error. See
#'   "Avoiding tolls, ferries and unpaved streets".
#'
#' @section The stops a ride passes:
#' A leg says where its ride boards and alights. The stops in between, and
#' the times at each, come from joining the legs to the tables of
#' [transit_patterns()]: with `ride_details = TRUE`, the rows of
#' `pattern_stops` of the leg's `pattern` whose `stop_sequence` is from
#' `board_stop_sequence` to `alight_stop_sequence` are the stops of the
#' ride, in order, and the rows of `stop_times` of the same `pattern`,
#' `trip_id` and `stop_sequence` give when the vehicle is at each.
#'
#' ```r
#' legs <- detailed_itineraries(network, origins, destinations,
#'                              mode = c("WALK", "TRANSIT"),
#'                              departure_datetime = departure,
#'                              ride_details = TRUE, drop_geometry = TRUE)
#' tables <- transit_patterns(network, stop_times = TRUE)
#' rides <- legs[!is.na(legs$pattern), ]
#' # one row per stop of each ride, boarding and alighting stops included
#' stops <- merge(rides, tables$pattern_stops, by = "pattern")
#' stops <- stops[stops$stop_sequence >= stops$board_stop_sequence &
#'                stops$stop_sequence <= stops$alight_stop_sequence, ]
#' # and when the vehicle is at each (seconds after midnight)
#' stops <- merge(stops, tables$stop_times,
#'                by = c("pattern", "trip_id", "stop_sequence"))
#' ```
#'
#' @return With `drop_geometry = FALSE`, an `sf` of `LINESTRING`s in
#'   EPSG:4326; otherwise a table without geometry. One row per leg (`segment`) of
#'   each itinerary (`option`), with `from_id`, `from_lat`, `from_lon`,
#'   `to_id`, `to_lat`, `to_lon`, `option`, `departure_time`,
#'   `total_duration` (minutes), `total_distance` (metres), `segment`,
#'   `mode`, `segment_duration`, `wait` (minutes), `distance` (metres),
#'   `route` and, with `ride_details`, the seven columns of the ride and,
#'   with `osm_link_ids`, the four id columns; with public transport on a
#'   network with frequency-based trips, also `expected_wait` (after
#'   `wait`; see "Frequency-based trips"); with a
#'   `fare_structure`, also `total_fare` (after `total_distance`) and
#'   `cumulative_fare` (after `mode`), the fare paid up to the end of the
#'   leg. On a network built with `road_features = TRUE`, four more columns after
#'   `route`: `toll_distance`, `ferry_distance` and `unpaved_distance`, the
#'   metres of the whole trip by car that have a toll, are on a ferry and are
#'   unpaved (`NA` for any other trip), and `not_avoided`, what `avoid` asked
#'   for and could not be avoided, its names with `;` between them, as in
#'   `"toll;ferry"`, and `""` when nothing was given up. Pairs without an itinerary have no rows. With `output_dir`,
#'   one CSV file per pair with itineraries is written,
#'   `from_<origin id>_to_<destination id>.csv` (the geometry as WKT text), and `output_dir` is returned.
#'
#'   `r doc_output_class(sf = TRUE)` With "data.table", both are
#'   `data.table`s.
#' @family routing functions
#' @export
#' @examplesIf requireNamespace("sf", quietly = TRUE)
#' data_path <- system.file("extdata/spo", package = "peabiru")
#' network <- build_network(data_path, n_threads = 2)
#' points <- read.csv(file.path(data_path, "spo_points.csv"))
#'
#' trips <- detailed_itineraries(
#'   network, points[1:3, ], points[4:6, ],
#'   mode = "WALK",
#'   departure_datetime = as.POSIXct("2019-05-13 14:00:00",
#'                                   tz = "America/Sao_Paulo"),
#'   n_threads = 2
#' )
#' head(trips)
#'
#' # by public transport; the sample's routes run by frequency, so the
#' # rides have expected waits (and a message says so)
#' ride <- detailed_itineraries(
#'   network, points[1, ], points[14, ],
#'   mode = c("WALK", "TRANSIT"),
#'   departure_datetime = as.POSIXct("2019-05-13 14:00:00",
#'                                   tz = "America/Sao_Paulo"),
#'   drop_geometry = TRUE, n_threads = 2
#' )
#' ride[, c("mode", "segment_duration", "wait", "expected_wait", "route")]
detailed_itineraries <- function(network,
                                 origins,
                                 destinations,
                                 mode = "WALK",
                                 mode_egress = "WALK",
                                 departure_datetime = NULL,
                                 time_window = 10L,
                                 suboptimal_minutes = 0L,
                                 max_walk_time = Inf,
                                 max_bike_time = Inf,
                                 max_car_time = Inf,
                                 max_trip_duration = 120L,
                                 walk_speed = 3.6,
                                 bike_speed = 12,
                                 max_rides = 3,
                                 max_lts = 2,
                                 shortest_path = TRUE,
                                 all_to_all = FALSE,
                                 fare_structure = NULL,
                                 max_fare = Inf,
                                 new_carspeeds = NULL,
                                 carspeed_scale = 1,
                                 new_lts = NULL,
                                 n_threads = Inf,
                                 verbose = FALSE,
                                 progress = TRUE,
                                 drop_geometry = FALSE,
                                 osm_link_ids = FALSE,
                                 output_dir = NULL,
                                 ride_details = FALSE,
                                 avoid = NULL) {
  kind <- output_class()
  assert_network(network)
  origins <- assign_points_input(origins, "origins", unique_ids = all_to_all)
  destinations <- assign_points_input(destinations, "destinations", unique_ids = all_to_all)
  od <- expand_od_pairs(origins, destinations, all_to_all)
  origins <- od$origins
  destinations <- od$destinations

  if (!is.null(output_dir)) {
    if (anyDuplicated(data.frame(origins$id, destinations$id)) > 0) {
      stop("With 'output_dir', origin-destination pairs must be unique, because ",
           "each pair is written to a file named 'from_<id>_to_<id>.csv'.",
           call. = FALSE)
    }
    bad_ids <- unique(grep("[/\\\\:*?\"<>|]", c(origins$id, destinations$id), value = TRUE))
    if (length(bad_ids) > 0) {
      stop("With 'output_dir', ids cannot contain characters that are not ",
           "allowed in file names (/ \\ : * ? \" < > |). Invalid id(s): ",
           paste0("\"", bad_ids, "\"", collapse = ", "), ".", call. = FALSE)
    }
  }

  mode_list <- assign_mode(mode, mode_egress)
  departure <- assign_departure(departure_datetime, mode_list)
  # public transport on a network with frequency-based trips is routed
  # with expected waits (see "Frequency-based trips")
  expected_waits <- FALSE
  if (mode_list$transit) {
    check_transit_availability_on_date(network, departure)
    expected_waits <- isTRUE(rs_network_info(network$ptr)$frequencies)
  }

  max_walk_time <- assign_max_street_time(max_walk_time, walk_speed, max_trip_duration, "walk")
  max_bike_time <- assign_max_street_time(max_bike_time, bike_speed, max_trip_duration, "bike")
  max_car_time <- assign_max_street_time(max_car_time, NULL, max_trip_duration, "car")
  max_trip_duration <- assign_max_trip_duration(
    max_trip_duration, mode_list, max_walk_time, max_bike_time, max_car_time
  )
  assert_flag(shortest_path, "shortest_path")
  assert_flag(drop_geometry, "drop_geometry")
  assert_flag(osm_link_ids, "osm_link_ids")
  assert_flag(ride_details, "ride_details")
  if (isTRUE(drop_geometry) && isTRUE(osm_link_ids)) {
    cli_abort_text(paste("To set osm_link_ids to `TRUE`, the parameter 'drop_geometry'",
                         "must also be `FALSE`"))
  }
  time_window <- assert_count(time_window, "time_window", positive = TRUE)
  check_draws(1L, time_window,
              mcraptor = mode_list$transit && !expected_waits &&
                !(shortest_path && is.null(fare_structure)))
  check_speed(walk_speed, "walk")
  check_speed(bike_speed, "bike")
  max_rides <- assert_count(max_rides, "max_rides", positive = TRUE)
  max_lts <- check_max_lts(max_lts)
  threads <- assign_n_threads(n_threads)
  check_messages(verbose, progress)
  check_fares(fare_structure, max_fare, network)
  check_output_dir(output_dir)
  suboptimal_minutes <- assert_count(suboptimal_minutes, "suboptimal_minutes")
  if (!is.null(fare_structure) && suboptimal_minutes > 0) {
    stop("Assertion on 'suboptimal_minutes' failed: Must be 0 when calculating ",
         "fares with detailed_itineraries().", call. = FALSE)
  }
  if (shortest_path && suboptimal_minutes > 0) {
    stop("Assertion on 'suboptimal_minutes' failed: Must be 0 when ",
         "'shortest_path' is TRUE.", call. = FALSE)
  }
  if (expected_waits && suboptimal_minutes > 0) {
    stop("Assertion on 'suboptimal_minutes' failed: Must be 0 on a network ",
         "with frequency-based trips, whose alternatives are the fastest trip ",
         "of each departure minute (none slower is kept).", call. = FALSE)
  }
  avoid <- assign_avoid(avoid, network, mode_list)
  scenario <- scenario_spec(new_carspeeds, carspeed_scale, new_lts, network)
  if (is.null(output_dir) && !drop_geometry && !requireNamespace("sf", quietly = TRUE)) {
    stop("Package 'sf' is needed for the geometry of detailed itineraries; ",
         "install it or use 'drop_geometry = TRUE'.", call. = FALSE)
  }

  output <- if (is.null(output_dir)) NULL else {
    list(dir = path.expand(output_dir), from_ids = origins$id, to_ids = destinations$id)
  }
  res <- raise_if_stopped(rs_detailed_itineraries(
    network$ptr, origins$lat, origins$lon, destinations$lat, destinations$lon,
    mode_list$direct_modes, mode_list$transit_mode, mode_list$egress_mode,
    departure$yyyymmdd, departure$seconds, time_window,
    max_walk_time, max_bike_time, max_car_time, max_trip_duration,
    as.double(walk_speed), as.double(bike_speed), max_rides,
    max_lts, shortest_path, threads, drop_geometry, scenario, osm_link_ids, output,
    suboptimal_minutes, fare_structure, as.double(max_fare),
    # for tests: make the first router fail, so that the fallback runs
    isTRUE(getOption("peabiru.fail_fast_raptor")), ride_details, avoid
  ))
  for (w in res$warnings) warning(w, call. = FALSE)
  if (!is.null(res$expected_wait_note)) {
    message(structure(class = c("peabiru_expected_wait", "message", "condition"), list(
      message = paste0(res$expected_wait_note, "\n"), call = NULL
    )))
  }
  if (!is.null(output_dir)) return(output_dir)

  i <- res$pair
  # the fare columns are NULL without a fare structure, and left out, as are
  # those of the road features on a network without them
  out <- new_df(Filter(Negate(is.null), list(
    from_id = origins$id[i], from_lat = origins$lat[i], from_lon = origins$lon[i],
    to_id = destinations$id[i], to_lat = destinations$lat[i], to_lon = destinations$lon[i],
    option = res$option, departure_time = res$departure_time,
    total_duration = res$total_duration, total_distance = res$total_distance,
    total_fare = res$total_fare,
    segment = res$segment, mode = res$mode, cumulative_fare = res$cumulative_fare,
    segment_duration = res$segment_duration,
    wait = res$wait, expected_wait = res$expected_wait,
    distance = res$distance, route = res$route,
    toll_distance = res$road$toll_distance, ferry_distance = res$road$ferry_distance,
    unpaved_distance = res$road$unpaved_distance, not_avoided = res$road$not_avoided
  )))
  if (osm_link_ids) {
    out$osm_id_list <- res$osm_id_list
    out$edge_id_list <- res$edge_id_list
    out$board_stop_id <- res$board_stop_id
    out$alight_stop_id <- res$alight_stop_id
  }
  out <- with_ride_details(out, res$ride)
  if (drop_geometry) return(as_output(out, kind))
  # WKT read by sf, then an sf in EPSG:4326
  out$geometry <- if (nrow(out) > 0) {
    sf::st_as_sfc(res$geometry)
  } else {
    sf::st_sfc(sf::st_linestring(), crs = 4326)[0]
  }
  as_output_sf(sf::st_sf(out, crs = 4326), kind, data_table = TRUE)
}

# The legs with the columns of `ride_details` (a list, or NULL without it)
# after `route` (and the columns of the road features); the two stop columns of `osm_link_ids`, which they have
# too, are then left out.
with_ride_details <- function(legs, ride) {
  if (is.null(ride)) return(legs)
  legs <- unclass_df(legs)
  legs <- legs[setdiff(names(legs), names(ride))]
  at <- max(match(c("route", "not_avoided"), names(legs)), na.rm = TRUE)
  new_df(c(legs[seq_len(at)], ride, legs[-seq_len(at)]))
}

# The pairs to route: every origin with every destination, or row by row.
expand_od_pairs <- function(origins, destinations, all_to_all) {
  assert_flag(all_to_all, "all_to_all")
  n_origs <- nrow(origins)
  n_dests <- nrow(destinations)
  if (all_to_all || n_origs == 1 || n_dests == 1) {
    origins <- origins[rep(seq_len(n_origs), each = n_dests), ]
    destinations <- destinations[rep(seq_len(n_dests), times = n_origs), ]
    if (!all_to_all && (n_origs > 1 || n_dests > 1)) {
      if (n_origs == 1) {
        message("'origins' was expanded to match the number of destinations.")
      } else {
        message("'destinations' was expanded to match the number of origins.")
      }
    }
  } else if (n_origs != n_dests) {
    stop("When 'all_to_all' is FALSE, 'origins' and 'destinations' must either ",
         "have the same number of rows or one of them must have only one row.",
         call. = FALSE)
  }
  list(origins = origins, destinations = destinations)
}
