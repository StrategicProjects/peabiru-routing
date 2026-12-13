# Public transport scenarios: modifications of the timetable, and the
# network derived from another with them applied.

# A time of day "HH:MM" or "HH:MM:SS" (hours can pass 24) in seconds, or NA
# for NULL.
scenario_time <- function(x, name) {
  if (is.null(x)) {
    return(NA_integer_)
  }
  ok <- is.character(x) && length(x) == 1L && !is.na(x) &&
    grepl("^[0-9]{1,3}:[0-5][0-9](:[0-5][0-9])?$", x)
  if (!ok) {
    cli_abort_text(bullets = c(
      x = paste0("`", name, "` must be a time of day."),
      i = "Use a single \"HH:MM\" or \"HH:MM:SS\" string (hours can pass 24)."
    ))
  }
  p <- as.integer(strsplit(x, ":", fixed = TRUE)[[1]])
  p[1] * 3600L + p[2] * 60L + if (length(p) == 3L) p[3] else 0L
}

# The ids of an argument: a character vector without NA or "", with at
# least one element unless `null_ok`.
scenario_ids <- function(x, name, null_ok = TRUE) {
  if (is.null(x) && null_ok) {
    return(character(0))
  }
  if (is.factor(x)) x <- as.character(x)
  if (!is.character(x) || length(x) == 0L || anyNA(x) || any(!nzchar(x))) {
    cli_abort_text(paste0("`", name, "` must be a character vector of ids",
                          if (null_ok) ", or `NULL`." else "."))
  }
  unique(x)
}

scenario_factor <- function(factor) {
  ok <- is.numeric(factor) && length(factor) == 1L && is.finite(factor) && factor > 0
  if (!ok) {
    cli_abort_text("`factor` must be a single positive number.")
  }
  as.numeric(factor)
}

new_transit_modification <- function(type, route_id, direction_id, pattern, trip_id,
                                     start, end, factor = NA_real_,
                                     from_stop_id = NA_character_,
                                     to_stop_id = NA_character_, more = list()) {
  route_id <- if (identical(type, "add_stops")) {
    character(0)
  } else {
    scenario_ids(route_id, "route_id", null_ok = FALSE)
  }
  if (!is.null(direction_id)) {
    ok <- is.numeric(direction_id) && length(direction_id) == 1L &&
      !is.na(direction_id) && direction_id %in% c(0, 1)
    if (!ok) cli_abort_text("`direction_id` must be 0, 1 or `NULL`.")
  }
  if (!is.null(pattern)) {
    assert_integerish(pattern, "pattern", lower = 0, min_len = 1)
  }
  start <- scenario_time(start, "start")
  end <- scenario_time(end, "end")
  if (!is.na(start) && !is.na(end) && start >= end) {
    cli_abort_text("`start` must be before `end`.")
  }
  structure(
    c(list(type = type,
           route_id = route_id,
           direction_id = if (is.null(direction_id)) NA_integer_ else as.integer(direction_id),
           pattern = if (is.null(pattern)) integer(0) else unique(as.integer(pattern)),
           trip_id = scenario_ids(trip_id, "trip_id"),
           start = start,
           end = end,
           factor = factor,
           from_stop_id = from_stop_id,
           to_stop_id = to_stop_id),
      more),
    class = "peabiru_transit_modification"
  )
}

# The ids of the stops of a line, in order: a character vector without NA
# or "", of at least `min_len` stops (repeats allowed).
scenario_stops <- function(x, name, min_len) {
  if (is.null(x) && min_len == 0L) {
    return(character(0))
  }
  if (is.factor(x)) x <- as.character(x)
  if (!is.character(x) || anyNA(x) || any(!nzchar(x)) || length(x) < min_len) {
    cli_abort_text(paste0(
      "`", name, "` must be a character vector of stop ids",
      if (min_len > 0L) paste0(", at least ", min_len, " of them.") else ", or `NULL`."
    ))
  }
  x
}

# `speed` or `times` of a new route or of a new way, one of the two:
# list(speed =, times =) with NA and NULL for the one not given.
scenario_stretches <- function(speed, times, n_stops) {
  if (is.null(speed) == is.null(times)) {
    cli_abort_text(bullets = c(
      x = "Give `speed` or `times`, one of the two.",
      i = paste0("`speed`: km/h along the streets between the stops; ",
                 "`times`: seconds of each stretch between two stops.")
    ))
  }
  if (!is.null(speed)) {
    ok <- is.numeric(speed) && length(speed) == 1L && is.finite(speed) && speed > 0
    if (!ok) cli_abort_text("`speed` must be a single positive number, in km/h.")
    return(list(speed = as.numeric(speed), times = NULL))
  }
  assert_integerish(times, "times", lower = 1, min_len = 1)
  if (length(times) != n_stops - 1L) {
    cli_abort_text(paste0(
      "`times` must have one time for each stretch between two stops: ",
      n_stops - 1L, ", not ", length(times), "."
    ))
  }
  list(speed = NA_real_, times = as.integer(times))
}

scenario_dwell <- function(dwell) {
  assert_integerish(dwell, "dwell", lower = 0, min_len = 1, max_len = 1)
  as.integer(dwell)
}

scenario_direction <- function(direction_id) {
  if (!is.null(direction_id)) {
    ok <- is.numeric(direction_id) && length(direction_id) == 1L &&
      !is.na(direction_id) && direction_id %in% c(0, 1)
    if (!ok) cli_abort_text("`direction_id` must be 0, 1 or `NULL`.")
  }
  direction_id
}

#' Modifications of a public transport scenario
#'
#' Each function describes one change to the timetable of a network, to
#' give to [apply_transit_scenario()]: more or fewer departures
#' (`scale_frequency()`), trips taken out (`remove_trips()`), faster or
#' slower running (`adjust_speed()`). They only describe the change: the
#' routes, patterns, trips and stops are looked up when the scenario is
#' applied. New stops, new routes and trips sent another way are in
#' [add_route()].
#'
#' @section Which trips:
#' A modification acts on the trips of the routes in `route_id`. The other
#' arguments narrow them down, one after the other: `direction_id`,
#' `pattern`, `trip_id` and the time of day from `start` to `end` (`end`
#' not included). A scheduled trip is in the period when it leaves its
#' first stop in it. Of a trip of `frequencies.txt`, the part of its
#' periods inside it is: an entry from 06:00 to 10:00 with `start =
#' "07:00"` and `end = "09:00"` is changed from 07:00 to 09:00 and stays
#' as it was before and after. A selection that holds no trip is an error
#' that says which modification, and at which step it became empty.
#'
#' The trips are those of every service of the feed: weekdays, Saturdays
#' and Sundays alike.
#'
#' @section `scale_frequency()`:
#' For trips of `frequencies.txt` the headway of each period is divided by
#' `factor` and rounded to the second (halves up, at least 1 second).
#'
#' Scheduled trips are taken group by group: the selected trips of one
#' pattern and one service, in order of departure. A group of `n` trips
#' becomes one of `m = round(n * factor)` trips (halves up, at least 1; a
#' group of a single trip is left as it is). The first and the last
#' departure of the group stay, and the new departures in between are
#' spread along the old ones: new trip `j` (from 0) stands at position
#' `j * (n - 1) / (m - 1)` of the old sequence, and leaves at the time in
#' that proportion between the two old departures around it (to the
#' second, halves up). With `m = 1` the single trip stands in the middle.
#' Where the old trips were evenly spaced so are the new ones, and where
#' they were denser (a peak) the new ones are denser too. Each new trip
#' runs with the times between stops of the old trip nearest to it in
#' departure time (the earlier of two equally near). Of the new trips
#' that follow the same old trip, the nearest to it keeps its `trip_id`
#' and `block_id`; the others are named `"<trip_id>:s1"`,
#' `"<trip_id>:s2"`, ... and have no block.
#'
#' Trips come in whole numbers, group by group, so the departures of a route
#' are multiplied by about `factor`, not exactly: a group of four trips gains
#' none with a factor of 1.1, and a short period leaves many routes with
#' small groups. [transit_scenario_summary()] gives the trips before and
#' after, which say what was obtained.
#'
#' A `factor` of 1 changes nothing.
#'
#' @section `remove_trips()`:
#' The selected scheduled trips are taken out. Of a trip of
#' `frequencies.txt`, the selected part of its periods is taken out, and
#' the trip when no period is left. A pattern left without trips stays in
#' the tables of [transit_patterns()] (with `n_trips` 0 and, having no
#' trips to take it from, `direction_id` `NA`), so that the pattern numbers
#' of the scenario are those of the network it came from.
#'
#' @section `adjust_speed()`:
#' The running time of the selected trips is divided by `factor`: the time
#' from the departure from the first stop of the stretch to the arrival at
#' each stop after it, rounded to the second (halves up). The time a trip
#' stands at each stop and its departure from the first stop are kept, so
#' every stop after the start of the stretch is reached earlier (`factor`
#' above 1) or later. Without `from_stop_id` and `to_stop_id` the stretch
#' is the whole trip. With them it goes from the first time the pattern
#' calls at `from_stop_id` to the next time it calls at `to_stop_id`, and
#' the stops after the stretch are shifted by the time gained or lost in
#' it; patterns that do not call at the two stops in that order are not
#' selected.
#'
#' A trip of `frequencies.txt` whose periods are only in part inside
#' `start` and `end` is split in two: the trip itself keeps the periods
#' outside, with the old times, and a trip named `"<trip_id>:a1"` has the
#' periods inside, with the new ones.
#'
#' @param route_id A character vector, the 'GTFS' `route_id` of the routes
#'   (as in [transit_patterns()]). An id that two feeds share names the
#'   routes of both.
#' @param factor A positive number. For `scale_frequency()`, what the
#'   number of departures is multiplied by (2: twice the departures, half
#'   the headway). For `adjust_speed()`, what the speed is multiplied by
#'   (1.2: 20% faster).
#' @param direction_id `0` or `1`: only the trips with this 'GTFS'
#'   `direction_id`. `NULL`, the default, for both.
#' @param pattern An integer vector: only the trips of these patterns
#'   (numbered from 0, as in [transit_patterns()]), which must be patterns
#'   of the routes. `NULL`, the default, for all.
#' @param trip_id A character vector: only the trips with these 'GTFS'
#'   `trip_id`s, as in the feed. `NULL`, the default, for all.
#' @param start,end Strings `"HH:MM"` or `"HH:MM:SS"` (hours can pass 24,
#'   for trips after midnight of the service day): the time of day the
#'   modification is for, `end` not included. `NULL`, the default, for no
#'   limit on that side.
#' @param from_stop_id,to_stop_id Strings, the stops (as
#'   `"<feed>:<stop_id>"`, the `stop_id` of [transit_patterns()]) where the
#'   stretch with the new speed starts and ends. Both or neither.
#'
#' @return An object of class `peabiru_transit_modification`, to give to
#'   [apply_transit_scenario()] (alone or in a list with others).
#' @family transit scenario functions
#' @export
#' @examples
#' # twice the departures of two routes in the morning peak
#' scale_frequency(c("CPTM L07", "CPTM L10"), 2, start = "06:00", end = "09:00")
#'
#' # one direction of a route, off after 22:00
#' remove_trips("CPTM L07", direction_id = 1, start = "22:00")
#'
#' # 20% faster on the whole route
#' adjust_speed("CPTM L07", 1.2)
scale_frequency <- function(route_id, factor, direction_id = NULL, pattern = NULL,
                            trip_id = NULL, start = NULL, end = NULL) {
  new_transit_modification("scale_frequency", route_id, direction_id, pattern,
                           trip_id, start, end, factor = scenario_factor(factor))
}

#' @rdname scale_frequency
#' @export
remove_trips <- function(route_id, direction_id = NULL, pattern = NULL,
                         trip_id = NULL, start = NULL, end = NULL) {
  new_transit_modification("remove_trips", route_id, direction_id, pattern,
                           trip_id, start, end)
}

#' @rdname scale_frequency
#' @export
adjust_speed <- function(route_id, factor, from_stop_id = NULL, to_stop_id = NULL,
                         direction_id = NULL, pattern = NULL, trip_id = NULL,
                         start = NULL, end = NULL) {
  factor <- scenario_factor(factor)
  assert_string(from_stop_id, "from_stop_id", null_ok = TRUE)
  assert_string(to_stop_id, "to_stop_id", null_ok = TRUE)
  if (is.null(from_stop_id) != is.null(to_stop_id)) {
    cli_abort_text("`from_stop_id` and `to_stop_id` must be given together.")
  }
  new_transit_modification(
    "adjust_speed", route_id, direction_id, pattern, trip_id, start, end,
    factor = factor,
    from_stop_id = if (is.null(from_stop_id)) NA_character_ else from_stop_id,
    to_stop_id = if (is.null(to_stop_id)) NA_character_ else to_stop_id
  )
}

scenario_format_stretches <- function(x) {
  if (is.null(x$times)) paste0(format(x$speed), " km/h") else "given times"
}

scenario_clock <- function(s) {
  sprintf("%02d:%02d:%02d", s %/% 3600L, (s %% 3600L) %/% 60L, s %% 60L)
}

#' @export
format.peabiru_transit_modification <- function(x, ...) {
  what <- switch(x$type,
    scale_frequency = paste0("scale_frequency by ", format(x$factor)),
    remove_trips = "remove_trips",
    adjust_speed = paste0(
      "adjust_speed by ", format(x$factor),
      if (!is.na(x$from_stop_id)) paste0(" from ", x$from_stop_id, " to ", x$to_stop_id)
    ),
    add_stops = paste0("add_stops: ", length(x$stop_id), " stops"),
    add_route = paste0(
      "add_route: ", length(x$stop_id), " stops, ", length(x$headway), " periods, ",
      scenario_format_stretches(x)
    ),
    reroute = paste0(
      "reroute from ", x$from_stop_id, " to ", x$to_stop_id,
      if (length(x$stop_id) > 0L) paste0(" via ", paste(x$stop_id, collapse = ", ")),
      ", ", scenario_format_stretches(x)
    )
  )
  if (identical(x$type, "add_stops")) {
    return(what)
  }
  period <- if (!is.na(x$start) || !is.na(x$end)) {
    paste0(", ", if (is.na(x$start)) "start of the day" else scenario_clock(x$start),
           " to ", if (is.na(x$end)) "end of the day" else scenario_clock(x$end))
  }
  paste0(
    what, ": route_id ", paste(x$route_id, collapse = ", "),
    if (!is.na(x$direction_id)) paste0(", direction_id ", x$direction_id),
    if (length(x$pattern) > 0L) paste0(", pattern ", paste(x$pattern, collapse = ", ")),
    if (length(x$trip_id) > 0L) paste0(", ", length(x$trip_id), " trip_id"),
    period
  )
}

#' @export
print.peabiru_transit_modification <- function(x, ...) {
  cat("<peabiru_transit_modification> ", format(x), "\n", sep = "")
  invisible(x)
}

#' Apply a public transport scenario to a network
#'
#' `apply_transit_scenario()` gives a new network: `network` changed by
#' the modifications, one after the other. The new network is used like
#' any other, by every function of the package ([travel_time_matrix()],
#' [accessibility()], [detailed_itineraries()], [trip_options()],
#' [transit_supply()], [save_network()], ...), and `network` stays as it
#' was, so results before and after are two calls with two networks.
#' `transit_scenario_summary()` says what each modification did.
#'
#' What the two networks hold in common in memory depends on the
#' scenario. With changes to the timetable alone ([scale_frequency()],
#' [remove_trips()], [adjust_speed()]) it is the streets, the stops and
#' the walking times between them, and only the timetables of the
#' patterns that change are copied: a scenario takes a fraction of a
#' second and little memory, whatever the size of the network. With new
#' routes or trips sent another way ([add_route()], [reroute()]) the
#' transfers between stops are found again for the new network. With new
#' stops ([add_stops()]) the new network has its own copy of the streets,
#' with the new stops linked to them, and of the walking times from the
#' stops. A scenario can be applied to a scenario.
#'
#' Patterns keep their numbers, stops and lines, and new stops and
#' patterns come after the ones the network has, so the tables of
#' [transit_patterns()] and [transit_supply()] of the two networks can be
#' compared row by row. The results are those of a network built from
#' 'GTFS' feeds with the same changes written into them, except for what a
#' build takes from the order of the trips (the pattern numbers, the
#' order of the routes, and the line of a pattern, drawn along the shape
#' of its first trip).
#'
#' The modifications change public transport only: `fare_structure` and
#' the street scenarios (`new_carspeeds`, `new_lts`) of the routing
#' functions work on the new network as on any other.
#'
#' @param network A network built by [build_network()] (or derived from one by
#'   this function).
#' @param modifications A modification ([scale_frequency()],
#'   [remove_trips()], [adjust_speed()], [add_stops()], [add_route()],
#'   [reroute()]) or a list of them, applied in order: each one sees the
#'   network the ones before it left.
#'
#' @return `apply_transit_scenario()`: a network (see [build_network()]).
#'   With an empty list, `network` itself.
#'
#'   `transit_scenario_summary()`: a table with one row per modification,
#'   in the order they were applied (along every scenario that led to the
#'   network; no rows for a network as built):
#'   * `modification`: its position, from 1;
#'   * `type`: `"scale_frequency"`, `"remove_trips"`, `"adjust_speed"`,
#'     `"add_stops"`, `"add_route"` or `"reroute"`;
#'   * `route_id`: the routes, separated by `|` (empty for `add_stops`);
#'   * `factor`: `NA` for the types that take none;
#'   * `patterns`: patterns with selected trips; for `add_route`, the
#'     pattern added (1);
#'   * `stops_added`: stops added to the network (`add_stops`);
#'   * `trips_before` and `trips_after`: scheduled trips selected, and the
#'     trips in their place afterwards (for `reroute`, the same trips, on
#'     their new way);
#'   * `departures_before` and `departures_after`: departures of the
#'     selected parts of the periods of trips of `frequencies.txt` (one at
#'     the start of each period and every headway after it, before its
#'     end), and of the periods in their place afterwards (for
#'     `add_route`, none before and the departures of the new route
#'     after).
#'
#'   The counts are over every service of the feeds, not those of one
#'   date: for a date, compare [transit_supply()] of the two networks.
#'   `r doc_output_class()`
#' @family transit scenario functions
#' @export
#' @examples
#' data_path <- system.file("extdata/spo", package = "peabiru")
#' network <- build_network(data_path, n_threads = 2)
#'
#' scenario <- apply_transit_scenario(network, list(
#'   scale_frequency("CPTM L07", 2, start = "06:00", end = "10:00"),
#'   adjust_speed("CPTM L10", 1.2),
#'   remove_trips("CPTM L11", direction_id = 1)
#' ))
#' transit_scenario_summary(scenario)
#'
#' # before and after, by route
#' before <- transit_supply(network, "2019-05-13")
#' after <- transit_supply(scenario, "2019-05-13")
#' routes <- c("CPTM L07", "CPTM L10", "CPTM L11")
#' before[before$route_id %in% routes, c("route_id", "direction_id", "trips", "headway_mean")]
#' after[after$route_id %in% routes, c("route_id", "direction_id", "trips", "headway_mean")]
apply_transit_scenario <- function(network, modifications) {
  assert_network(network)
  if (inherits(modifications, "peabiru_transit_modification")) {
    modifications <- list(modifications)
  }
  ok <- is.list(modifications) && !is.data.frame(modifications) &&
    all(vapply(modifications, inherits, logical(1), "peabiru_transit_modification"))
  if (!ok) {
    cli_abort_text(bullets = c(
      x = "`modifications` must be a modification or a list of modifications.",
      i = paste0("Make them with scale_frequency(), remove_trips(), adjust_speed(), ",
                 "add_stops(), add_route() and reroute().")
    ))
  }
  if (length(modifications) == 0L) {
    return(network)
  }
  ptr <- tryCatch(
    rs_apply_transit_scenario(network$ptr, lapply(unname(modifications), unclass)),
    error = function(e) stop(conditionMessage(e), call. = FALSE)
  )
  out <- network
  out$ptr <- ptr
  out
}

#' @rdname apply_transit_scenario
#' @export
transit_scenario_summary <- function(network) {
  kind <- output_class()
  assert_network(network)
  res <- rs_transit_scenario_summary(network$ptr)
  names(res)[names(res) == "kind"] <- "type"
  as_output(new_df(res), kind)
}

#' New stops, new routes and trips sent another way
#'
#' Modifications of a public transport scenario that change the lines of a
#' network, to give to [apply_transit_scenario()] alone or in a list with
#' others ([scale_frequency()], [remove_trips()], [adjust_speed()]):
#' `add_stops()` adds stops, `add_route()` adds a route that runs every so
#' many minutes along a list of stops, and `reroute()` sends trips of a
#' route another way between two of their stops. They only describe the
#' change: the stops, routes and streets are looked up when the scenario
#' is applied, and what cannot be done is an error that says which
#' modification and why.
#'
#' @section `add_stops()`:
#' The new stops are linked to the streets as the stops of a 'GTFS' feed
#' are when a network is built (to the nearest street that can be walked,
#' within 1.6 km), after the stops the network has and in the order
#' given, and the transfers and the walking times around them are found
#' as in a build. A stop that cannot be linked is an error that names it.
#' The stops have no service until a route calls at them: give
#' `add_stops()` before the `add_route()` or `reroute()` that uses them,
#' in the same list or in an earlier scenario.
#'
#' A `stop_id` is taken as written and must not be one the network has
#' (those are `"<feed>:<stop_id>"`, as in [transit_patterns()]). The
#' network of the scenario has its own copy of the streets, so applying
#' it takes longer and more memory than the other modifications. New
#' stops cannot be added to a network built with elevation (a `.tif`
#' file).
#'
#' @section `add_route()`:
#' Adds one pattern of a new route: a trip that leaves the first stop
#' every `headway` seconds in each period of `headways`, as an entry of
#' `frequencies.txt` with `exact_times = 0` (the routing functions take
#' the departures as unknown within the headway). `route_id` must not be
#' a route of the network. For the way back, give a second `add_route()`
#' with the same `route_id`, the stops in the other order and the other
#' `direction_id` (both with `direction_id`, the same `mode` and
#' `route_short_name`).
#'
#' The trip runs on the days of `service_id`, a service of the network
#' (as in the `trips` table of [transit_patterns()]). By default it runs
#' every day from the first to the last date on which the network has
#' service, on a service named `"peabiru:every_day"` that the scenario
#' adds; [check_transit_availability()] then shows service on every one of
#' those days.
#'
#' The time of each stretch between two stops is given in `times`
#' (seconds), or comes from `speed`: the length of the shortest way
#' between the two stops along the streets that cars may use (one-way
#' streets respected, turn restrictions not), at `speed` km/h, rounded to
#' the second and at least 1 second. Two stops without such a way between
#' them are an error that names them. The trip stands `dwell` seconds at
#' each stop but the first and the last.
#'
#' The route is drawn along the same ways on the streets (with `times`,
#' where there is no way between two stops, along a straight line), so
#' that [transit_network_to_sf()], the geometries of
#' [detailed_itineraries()] and the distances of [transit_patterns()],
#' [transit_supply()] and [assign_demand()] work as for a route of a feed.
#' Passengers can board and leave at every stop. The route has the agency
#' of the routes that call at its stops when they share one.
#'
#' @section `reroute()`:
#' The trips are chosen as in [scale_frequency()] (`route_id`, then
#' `direction_id`, `pattern`, `trip_id`, `start` and `end`), among the
#' patterns that call at `from_stop_id` and later at `to_stop_id`. From
#' the first call at `from_stop_id` to the next call at `to_stop_id`, the
#' stops in between are replaced by those of `via` (none, by default:
#' the trips go from one to the other without stopping). The times up to
#' the departure from `from_stop_id` are kept; the new stretches take
#' `times` or the time `speed` gives (as in `add_route()`), with `dwell`
#' seconds at each stop of `via`; and the times from `to_stop_id` on are
#' shifted by what was gained or lost, with the time the trip stood there
#' kept.
#'
#' The chosen trips move to a new pattern of the route, added after the
#' patterns the network has (or to the pattern of the route that has
#' those stops already). The old pattern stays, with the trips that were
#' not chosen: those of other times of day keep the old way. A trip of
#' `frequencies.txt` whose periods are only in part inside `start` and
#' `end` is split in two: the trip itself keeps the periods outside on
#' the old way, and a trip named `"<trip_id>:r1"` has the periods inside
#' on the new one. The new pattern is drawn along the old line up to
#' `from_stop_id` and after `to_stop_id`, and along the streets in
#' between.
#'
#' @param stops For `add_stops()`, a data frame with one row per new
#'   stop: `stop_id` (character), `lat` and `lon` (numeric, WGS 84) and,
#'   if wanted, `stop_name`. For `add_route()`, a character vector: the
#'   stops the route calls at, in order (as `"<feed>:<stop_id>"`, the
#'   `stop_id` of [transit_patterns()], or the id of a stop added by
#'   `add_stops()`), at least two.
#' @param route_id For `add_route()`, a string, the id of the new route.
#'   For `reroute()`, a character vector, the 'GTFS' `route_id` of the
#'   routes.
#' @param headways A data frame with one row per period of the day:
#'   `start` and `end` (strings `"HH:MM"` or `"HH:MM:SS"`; hours can pass
#'   24; `end` not included) and `headway` (seconds, above 0). The periods
#'   must not overlap.
#' @param speed A positive number, in km/h. Give `speed` or `times`.
#' @param times An integer vector, the seconds of each stretch between
#'   two stops in a row (above 0): one fewer than the stops of
#'   `add_route()`; for `reroute()`, one more than the stops of `via`.
#' @param route_short_name A string, the short name of the new route.
#'   `NULL`, the default, for none.
#' @param mode A string, the mode of the new route: `"BUS"` (the
#'   default), `"TRAM"`, `"SUBWAY"`, `"RAIL"`, `"FERRY"`, `"CABLE_CAR"`,
#'   `"GONDOLA"` or `"FUNICULAR"`.
#' @param direction_id `0` or `1`. For `add_route()`, the 'GTFS'
#'   `direction_id` of the new trip (`NULL`, the default, for none). For
#'   `reroute()`, only the trips with this `direction_id` (`NULL` for
#'   both).
#' @param dwell A whole number of seconds, from 0 (the default): the time
#'   the trips stand at each stop in between.
#' @param service_id A string, the 'GTFS' `service_id` of a service of
#'   the network. `NULL`, the default, for every day.
#' @param from_stop_id,to_stop_id Strings, the stops where the new way
#'   starts and ends.
#' @param via A character vector, the stops the trips call at between
#'   the two, in order. `NULL`, the default, for none.
#' @param pattern,trip_id,start,end Which trips: see [scale_frequency()].
#'
#' @return An object of class `peabiru_transit_modification`, to give to
#'   [apply_transit_scenario()] (alone or in a list with others).
#' @family transit scenario functions
#' @export
#' @examples
#' data_path <- system.file("extdata/spo", package = "peabiru")
#' network <- build_network(data_path, n_threads = 2)
#'
#' # the stops of bus route 2002-10
#' stops <- transit_patterns(network)$pattern_stops
#' stops <- stops$stop_id[stops$pattern == 0]
#'
#' # a new stop on a street the route does not pass
#' new_stop <- add_stops(data.frame(stop_id = "new:1", lat = -23.54365,
#'                                  lon = -46.63264, stop_name = "New stop"))
#' # a new route from the first stop of 2002-10 to its last by the new
#' # stop, every 10 minutes in the morning and every 20 until the evening,
#' # at 20 km/h
#' line <- add_route(
#'   "N1", c(stops[1], "new:1", stops[22]),
#'   headways = data.frame(start = c("06:00", "09:00"),
#'                         end = c("09:00", "20:00"),
#'                         headway = c(600, 1200)),
#'   speed = 20, route_short_name = "N1"
#' )
#' # in the afternoon the trips of 2002-10 go from their third stop to
#' # their sixth by the new stop
#' way <- reroute("2002-10", stops[3], stops[6], via = "new:1",
#'                times = c(90, 120), dwell = 15, start = "12:00", end = "18:00")
#'
#' scenario <- apply_transit_scenario(network, list(new_stop, line, way))
#' transit_scenario_summary(scenario)
#'
#' # the new route in the tables
#' tables <- transit_patterns(scenario, stop_times = TRUE)
#' tables$pattern_stops[tables$pattern_stops$pattern == 36, ]
#' tables$stop_times[tables$stop_times$trip_id == "N1:1", ]
add_route <- function(route_id, stops, headways, speed = NULL, times = NULL,
                      route_short_name = NULL, mode = "BUS", direction_id = NULL,
                      dwell = 0, service_id = NULL) {
  assert_string(route_id, "route_id")
  stops <- scenario_stops(stops, "stops", 2L)
  ok <- is.data.frame(headways) && nrow(headways) > 0L &&
    all(c("start", "end", "headway") %in% names(headways))
  if (!ok) {
    cli_abort_text(bullets = c(
      x = "`headways` must be a data frame with the columns `start`, `end` and `headway`.",
      i = "One row per period: `start` and `end` as \"HH:MM\", `headway` in seconds."
    ))
  }
  period_start <- vapply(as.character(headways$start), scenario_time, integer(1),
                         name = "headways$start", USE.NAMES = FALSE)
  period_end <- vapply(as.character(headways$end), scenario_time, integer(1),
                       name = "headways$end", USE.NAMES = FALSE)
  assert_integerish(headways$headway, "headways$headway", lower = 1)
  if (any(period_start >= period_end)) {
    cli_abort_text("Each `start` of `headways` must be before its `end`.")
  }
  stretches <- scenario_stretches(speed, times, length(stops))
  assert_string(route_short_name, "route_short_name", null_ok = TRUE)
  modes <- c("BUS", "TRAM", "SUBWAY", "RAIL", "FERRY", "CABLE_CAR", "GONDOLA", "FUNICULAR")
  if (!(is.character(mode) && length(mode) == 1L && mode %in% modes)) {
    cli_abort_text(paste0("`mode` must be one of ",
                          paste0("\"", modes, "\"", collapse = ", "), "."))
  }
  assert_string(service_id, "service_id", null_ok = TRUE)
  new_transit_modification(
    "add_route", route_id, scenario_direction(direction_id), NULL, NULL, NULL, NULL,
    more = list(
      stop_id = stops,
      headway_start = period_start,
      headway_end = period_end,
      headway = as.integer(headways$headway),
      speed = stretches$speed,
      times = stretches$times,
      dwell = scenario_dwell(dwell),
      mode = mode,
      route_short_name = if (is.null(route_short_name)) NA_character_ else route_short_name,
      service_id = if (is.null(service_id)) NA_character_ else service_id
    )
  )
}

#' @rdname add_route
#' @export
add_stops <- function(stops) {
  ok <- is.data.frame(stops) && nrow(stops) > 0L &&
    all(c("stop_id", "lat", "lon") %in% names(stops))
  if (!ok) {
    cli_abort_text(bullets = c(
      x = "`stops` must be a data frame with the columns `stop_id`, `lat` and `lon`.",
      i = "One row per new stop; `stop_name` is optional."
    ))
  }
  id <- stops$stop_id
  if (is.factor(id)) id <- as.character(id)
  if (!is.character(id) || anyNA(id) || any(!nzchar(id)) || anyDuplicated(id) > 0L) {
    cli_abort_text("`stops$stop_id` must be a character column of ids, each given once.")
  }
  place <- function(x, name, limit) {
    if (!is.numeric(x) || anyNA(x) || any(!is.finite(x)) || any(abs(x) > limit)) {
      cli_abort_text(paste0("`stops$", name, "` must be numbers from -", limit,
                            " to ", limit, ", without `NA`."))
    }
    as.numeric(x)
  }
  name <- stops[["stop_name"]]
  if (is.factor(name)) name <- as.character(name)
  if (!is.null(name) && !is.character(name)) {
    cli_abort_text("`stops$stop_name` must be a character column.")
  }
  new_transit_modification(
    "add_stops", NULL, NULL, NULL, NULL, NULL, NULL,
    more = list(
      stop_id = id,
      stop_lat = place(stops$lat, "lat", 90),
      stop_lon = place(stops$lon, "lon", 180),
      stop_name = if (is.null(name)) character(0) else name
    )
  )
}

#' @rdname add_route
#' @export
reroute <- function(route_id, from_stop_id, to_stop_id, via = NULL, speed = NULL,
                    times = NULL, dwell = 0, direction_id = NULL, pattern = NULL,
                    trip_id = NULL, start = NULL, end = NULL) {
  assert_string(from_stop_id, "from_stop_id")
  assert_string(to_stop_id, "to_stop_id")
  via <- scenario_stops(via, "via", 0L)
  stretches <- scenario_stretches(speed, times, length(via) + 2L)
  new_transit_modification(
    "reroute", route_id, direction_id, pattern, trip_id, start, end,
    from_stop_id = from_stop_id, to_stop_id = to_stop_id,
    more = list(
      stop_id = via,
      speed = stretches$speed,
      times = stretches$times,
      dwell = scenario_dwell(dwell)
    )
  )
}
