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
                                     to_stop_id = NA_character_) {
  route_id <- scenario_ids(route_id, "route_id", null_ok = FALSE)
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
    list(type = type,
         route_id = route_id,
         direction_id = if (is.null(direction_id)) NA_integer_ else as.integer(direction_id),
         pattern = if (is.null(pattern)) integer(0) else unique(as.integer(pattern)),
         trip_id = scenario_ids(trip_id, "trip_id"),
         start = start,
         end = end,
         factor = factor,
         from_stop_id = from_stop_id,
         to_stop_id = to_stop_id),
    class = "peabiru_transit_modification"
  )
}

#' Modifications of a public transport scenario
#'
#' Each function describes one change to the timetable of a network, to
#' give to [apply_transit_scenario()]: more or fewer departures
#' (`scale_frequency()`), trips taken out (`remove_trips()`), faster or
#' slower running (`adjust_speed()`). They only describe the change: the
#' routes, patterns, trips and stops are looked up when the scenario is
#' applied.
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
    )
  )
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
#' `apply_transit_scenario()` gives a new network: `network` with the
#' timetable changed by the modifications, one after the other. The new
#' network is used like any other, by every function of the package
#' ([travel_time_matrix()], [accessibility()], [detailed_itineraries()],
#' [trip_options()], [transit_supply()], [save_network()], ...), and
#' `network` stays as it was, so results before and after are two calls
#' with two networks. `transit_scenario_summary()` says what each
#' modification did.
#'
#' The streets, the stops and the walking times between them are the same
#' in memory for the two networks, and only the timetables of the patterns
#' that change are copied: a scenario takes a fraction of a second and
#' little memory, whatever the size of the network. A scenario can be
#' applied to a scenario.
#'
#' Patterns keep their numbers, stops and lines, so the tables of
#' [transit_patterns()] and [transit_supply()] of the two networks can be
#' compared row by row. The results are those of a network built from
#' 'GTFS' feeds with the same changes written into them, except for what a
#' build takes from the first trip of each pattern (the pattern numbers,
#' and the line of a pattern, drawn along the shape of its first trip).
#'
#' The modifications change the timetable only: `fare_structure` and the
#' street scenarios (`new_carspeeds`, `new_lts`) of the routing functions
#' work on the new network as on any other.
#'
#' @param network A network built by [build_network()] (or derived from one by
#'   this function).
#' @param modifications A modification ([scale_frequency()],
#'   [remove_trips()], [adjust_speed()]) or a list of them, applied in
#'   order: each one sees the timetable the ones before it left.
#'
#' @return `apply_transit_scenario()`: a network (see [build_network()]).
#'   With an empty list, `network` itself.
#'
#'   `transit_scenario_summary()`: a table with one row per modification,
#'   in the order they were applied (along every scenario that led to the
#'   network; no rows for a network as built):
#'   * `modification`: its position, from 1;
#'   * `type`: `"scale_frequency"`, `"remove_trips"` or `"adjust_speed"`;
#'   * `route_id`: the routes, separated by `|`;
#'   * `factor`: `NA` for `remove_trips`;
#'   * `patterns`: patterns with selected trips;
#'   * `trips_before` and `trips_after`: scheduled trips selected, and the
#'     trips in their place afterwards;
#'   * `departures_before` and `departures_after`: departures of the
#'     selected parts of the periods of trips of `frequencies.txt` (one at
#'     the start of each period and every headway after it, before its
#'     end), and of the periods in their place afterwards.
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
      i = "Make them with scale_frequency(), remove_trips() and adjust_speed()."
    ))
  }
  if (length(modifications) == 0L) {
    return(network)
  }
  modifications <- unname(modifications)
  column <- function(name, type) vapply(modifications, function(m) m[[name]], type)
  ptr <- tryCatch(rs_apply_transit_scenario(
    network$ptr,
    column("type", character(1)),
    lapply(modifications, function(m) m$route_id),
    column("direction_id", integer(1)),
    lapply(modifications, function(m) m$pattern),
    lapply(modifications, function(m) m$trip_id),
    column("start", integer(1)),
    column("end", integer(1)),
    column("factor", numeric(1)),
    column("from_stop_id", character(1)),
    column("to_stop_id", character(1))
  ), error = function(e) stop(conditionMessage(e), call. = FALSE))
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
