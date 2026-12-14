# transit_supply() and transit_vehicles(): what the timetable of a network
# offers on a date, and the vehicles that run it.

# A single date, as a `Date` or a "YYYY-MM-DD" string, as the number
# yyyymmdd.
supply_date <- function(date) {
  one <- length(date) == 1L && !is.na(date)
  if (one && inherits(date, "Date")) {
    return(as.integer(format(date, "%Y%m%d")))
  }
  if (!(one && is.character(date))) {
    cli_abort_text("`date` must be a single \"YYYY-MM-DD\" string or a Date object.")
  }
  if (!grepl("^[0-9]{4}-[0-9]{2}-[0-9]{2}$", date)) {
    cli_abort_text(bullets = c(
      x = "Invalid date format found in `date`.",
      i = "Please use the strict \"'YYYY-MM-DD'\" format."
    ))
  }
  parsed <- tryCatch(as.Date(date), error = function(e) as.Date(NA))
  if (is.na(parsed)) {
    cli_abort_text(bullets = c(
      x = "Could not parse `date`.",
      i = "The date is logically invalid (e.g., '2025-02-29')."
    ))
  }
  as.integer(gsub("-", "", date, fixed = TRUE))
}

# Times of day "HH:MM" or "HH:MM:SS" (hours can pass 24) in seconds.
supply_times <- function(x, what) {
  if (is.factor(x)) x <- as.character(x)
  ok <- is.character(x) & !is.na(x) &
    grepl("^[0-9]{1,3}:[0-5][0-9](:[0-5][0-9])?$", x)
  if (!is.character(x) || !all(ok)) {
    bad <- if (is.character(x)) paste0("\"", x[!ok][1], "\"") else class(x)[1]
    cli_abort_text(bullets = c(
      x = paste0("`time_bands`: the ", what, " of every band must be a time of day."),
      i = paste0("Use \"HH:MM\" or \"HH:MM:SS\" (hours can pass 24), not ", bad, ".")
    ))
  }
  parts <- strsplit(x, ":", fixed = TRUE)
  vapply(parts, function(p) {
    p <- as.integer(p)
    p[1] * 3600L + p[2] * 60L + if (length(p) == 3L) p[3] else 0L
  }, integer(1))
}

# The bands of `time_bands` as two integer vectors of seconds (empty for
# the single band of the whole day).
supply_bands <- function(time_bands) {
  if (is.null(time_bands)) {
    return(list(start = integer(0), end = integer(0)))
  }
  shape <- paste0("`time_bands` must be a data frame with the columns `start` and `end`, ",
                  "or a list of character vectors of length 2 (start, end).")
  if (is.data.frame(time_bands)) {
    if (!all(c("start", "end") %in% names(time_bands))) cli_abort_text(shape)
    start <- time_bands[["start"]]
    end <- time_bands[["end"]]
  } else if (is.list(time_bands)) {
    pairs <- vapply(time_bands, function(b) is.character(b) && length(b) == 2L, logical(1))
    if (!all(pairs)) cli_abort_text(shape)
    start <- vapply(time_bands, function(b) b[1], character(1))
    end <- vapply(time_bands, function(b) b[2], character(1))
  } else {
    cli_abort_text(shape)
  }
  if (length(start) == 0L) {
    cli_abort_text(paste0("`time_bands` must have at least one band ",
                          "(`NULL` is the whole day in one band)."))
  }
  list(start = supply_times(start, "start"), end = supply_times(end, "end"))
}

#' Supply of public transport by route and time band
#'
#' What the timetable of a network offers on a date: for each route and
#' direction (or route, or trip pattern) and each time band, the number of
#' trips, the headways, the running times, the length and speed of the
#' line, the vehicle-hours and vehicle-kilometres, and a planning estimate
#' of the cycle time and of the vehicles needed to keep the headway. It
#' reads the timetable the network routes on, so the 'GTFS' feeds do not
#' have to be read a second time with another tool.
#'
#' The trips counted are those whose service runs on `date` (see
#' [check_transit_availability()]). A trip belongs to the band in which it
#' leaves its first stop, and to none when that time is in no band. A trip
#' of `frequencies.txt` counts as its departures: one at the start of each
#' of its periods and every headway after it, before the period's end
#' (the table `frequencies` of [transit_patterns()]), each with the
#' running time of the trip.
#'
#' @section Cycle time and vehicles:
#' `cycle_time` and `vehicles` are a planning formula, not a schedule.
#' With `by = c("route_id", "direction_id")`, for a route with trips of
#' both directions in the band, the cycle is the median running time of
#' direction 0, plus that of direction 1, plus two layovers, and both rows
#' have it. Where the other direction is not there (a route with one
#' direction in the band, trips without `direction_id`, or rows that are
#' patterns), it is twice the row's median running time plus two layovers,
#' and `cycle_assumed` is `TRUE`: the way back is assumed to take as long.
#' `vehicles` is `cycle_time / headway_mean` rounded up, with the row's own
#' headway. With `by = "route_id"` the trips of the two directions are in
#' one row, their headways cannot be told apart, and the three columns are
#' `NA`. For the vehicles the timetable itself needs, trip by trip, see
#' [transit_vehicles()].
#'
#' @section Routes without `direction_id`:
#' Where the trips of a route have no 'GTFS' `direction_id`, the default
#' `by` cannot tell its two directions apart: the route has one row per
#' band, with `direction_id` `NA`, that holds the trips of both
#' directions. Its `headway_mean` and `headway_max` are then about half
#' those of each direction, and `vehicles` about twice (the cycle assumes
#' a way back, which the row already counts). A message of class
#' `peabiru_supply_direction` says once per call how many routes of the
#' result are so (`suppressMessages()` silences it); the table is the same
#' with or without it. For those routes use `by = "pattern"`, whose rows
#' are of one direction, and [transit_vehicles()] for the vehicles.
#'
#' @section Quantiles:
#' The median and the percentiles of running times are taken from the
#' sorted values without interpolation, the mean of the two neighbours
#' where the quantile falls exactly between two values: what
#' `quantile(x, p, type = 2)` gives. They are whole or half seconds.
#'
#' @inheritParams find_snap
#' @param date The date: a `Date` or a string in "YYYY-MM-DD" format.
#' @param time_bands The time bands: a data frame with the character
#'   columns `start` and `end`, or a list of character vectors of length 2
#'   (start, end), with times of day as `"HH:MM"` or `"HH:MM:SS"`. A band
#'   holds its start and not its end; times can pass `"24:00"`, as 'GTFS'
#'   times do after midnight; bands must not overlap. `NULL` (the default)
#'   is the whole service day in one band: from 00:00 to 24:00, stretched
#'   to whole hours to hold every departure when some are outside it.
#' @param by What a row is the supply of: `c("route_id", "direction_id")`
#'   (the default), `"route_id"` or `"pattern"` (the trip patterns of
#'   [transit_patterns()]).
#' @param layover Seconds a vehicle stands at each end of a round trip, in
#'   `cycle_time`. Defaults to 600.
#'
#' @return A table with one row per group and band with at least one trip,
#'   by group (routes in the order of the network, directions 0, 1 and then
#'   `NA`; or patterns) and band:
#'   * `pattern` (with `by = "pattern"`: the pattern's number, from 0),
#'     `route_id` (as in the feed), `route_short_name`, `mode` (`"BUS"`,
#'     `"RAIL"`, `"SUBWAY"`, ...) and `direction_id` (with the default
#'     `by`: 0, 1, or `NA` for the trips without one);
#'   * `band` (its position in `time_bands`, from 1), `band_start` and
#'     `band_end` (seconds after midnight);
#'   * `trips`, `first_departure` and `last_departure` (seconds after
#'     midnight of the service day, above 86400 past midnight);
#'   * `headway_mean` and `headway_max`: seconds between consecutive
#'     departures in the band (the mean is the last departure minus the
#'     first over the trips minus one); `NA` with fewer than two trips;
#'   * `running_time_median`, `running_time_p10` and `running_time_p90`:
#'     seconds from the departure from the first stop to the arrival at
#'     the last;
#'   * `distance`: metres of the line of the trips' pattern (the
#'     `shape_dist` of its last stop in [transit_patterns()]), the mean
#'     over the trips when they are of several patterns; `NA` when the
#'     line of one of them cannot be measured;
#'   * `speed_kmh`: `distance` over the median running time;
#'   * `vehicle_hours`: hours of the trips added up; `vehicle_km`:
#'     kilometres of the trips added up (`NA` when `distance` is);
#'   * `cycle_time` (seconds), `vehicles` and `cycle_assumed`: see the
#'     section on them; `vehicles` is `NA` without a headway.
#'
#'   A network without public transport, or a date without service, gives
#'   a table without rows. `r doc_output_class()`
#' @family network functions
#' @export
#' @examples
#' data_path <- system.file("extdata/spo", package = "peabiru")
#' network <- build_network(data_path, n_threads = 2)
#' supply <- transit_supply(network, "2019-05-13")
#' head(supply[, c("route_id", "direction_id", "trips", "headway_mean", "vehicles")])
#'
#' # by time band
#' bands <- list(c("05:00", "09:00"), c("09:00", "16:00"), c("16:00", "20:00"))
#' peak <- transit_supply(network, "2019-05-13", time_bands = bands, layover = 300)
#' head(peak[, c("route_id", "direction_id", "band", "trips", "headway_mean")])
transit_supply <- function(network,
                           date,
                           time_bands = NULL,
                           by = c("route_id", "direction_id"),
                           layover = 600) {
  kind <- output_class()
  assert_network(network)
  day <- supply_date(date)
  bands <- supply_bands(time_bands)
  group <- if (!is.character(by) || anyNA(by)) {
    NULL
  } else if (length(by) == 2L && setequal(by, c("route_id", "direction_id"))) {
    "route_direction"
  } else if (identical(by, "route_id")) {
    "route"
  } else if (identical(by, "pattern")) {
    "pattern"
  }
  if (is.null(group)) {
    cli_abort_text(paste0("`by` must be c(\"route_id\", \"direction_id\"), ",
                          "\"route_id\" or \"pattern\"."))
  }
  assert_count(layover, "layover")
  res <- rs_transit_supply(network$ptr, day, bands$start, bands$end, group,
                           as.integer(layover))
  if (!is.null(res$direction_note)) {
    peabiru_note(paste0(
      res$direction_note, " Use `by = \"pattern\"` for rows of one direction, and ",
      "transit_vehicles() for the vehicles the timetable needs."
    ), "peabiru_supply_direction")
  }
  res$direction_note <- NULL
  as_output(new_df(Filter(Negate(is.null), res)), kind)
}

#' Vehicles that run the trips of a date
#'
#' The vehicles needed to run the timetable of a network on a date, trip
#' by trip: which trips each vehicle runs, how many vehicles are on a trip
#' along the day, and, per route, the vehicles used, the peak, the hours
#' on trips and the hours standing between trips.
#'
#' Where the trips of a route have a 'GTFS' `block_id`, a block is one
#' vehicle. The other trips of the route are chained: a vehicle that ends
#' a trip at a stop can run a later trip of the same route that leaves
#' from the same stop (or from a stop within `terminal_radius`), no sooner
#' than `layover` after it arrived. Trips are taken by departure, and each
#' is given the vehicle that has waited longest at its first stop, or a
#' new one. For that way of chaining the number of vehicles is exact: no
#' other assignment of the trips to vehicles that only leave from where
#' they arrived uses fewer.
#'
#' Vehicles are never moved empty from one terminal to another, nor from a
#' route to another, so the count is what the timetable needs without
#' deadheading or interlining: a schedule with either can need fewer. A
#' block of the feed that has trips of two routes counts once in each, and
#' a block whose trips overlap in time takes as many vehicles as it needs.
#'
#' Read the count between two numbers. It is an upper bound: with
#' `terminal_radius` 0 a vehicle is only chained where it arrived, and the two
#' directions of a route often end at different stops of one terminal, so a
#' feed without `block_id` can ask for many more vehicles than its operator
#' runs. And `peak_vehicles`, the most vehicles on a trip at one time, is a
#' lower bound that no chaining goes under. The count falls as
#' `terminal_radius` grows, with no value that suits every network: choose it
#' from how far apart the terminals of the routes are, and look at how the
#' count moves around the value chosen.
#'
#' As in [transit_supply()], the trips are those whose service runs on
#' `date`, and a trip of `frequencies.txt` counts as its departures (which
#' are chained, whatever its `block_id`). The count of this function is
#' that of the timetable; the `vehicles` of [transit_supply()] is a
#' planning formula from the headway and the cycle time.
#'
#' @inheritParams transit_supply
#' @param layover Seconds a vehicle needs between reaching a terminal and
#'   leaving it on its next trip, when trips are chained. Defaults to 0:
#'   the fewest vehicles. Blocks of the feed are taken as they are.
#' @param resolution Seconds between the times of the table `in_service`.
#'   Defaults to 300.
#' @param terminal_radius Metres within which two terminals of a route
#'   are one place when trips are chained: stops at most this far apart in
#'   a straight line, directly or through other terminals of the route.
#'   Defaults to 0: a vehicle only leaves from the stop it arrived at.
#'
#' @return A list of three tables:
#'   * `blocks`, one row per trip of the day, by vehicle and then in the
#'     order the vehicle runs them: `vehicle` (from 1; numbered route by
#'     route and, within a route, by first departure), `route_id`,
#'     `block_id` (of a vehicle that runs a block of the feed; `NA` for
#'     chained trips), `trip_id` (that of the template for each departure
#'     of a frequency trip), `pattern` (as in [transit_patterns()]),
#'     `departure` and `arrival` (seconds after midnight of the service
#'     day), `from_stop_id` and `to_stop_id` (`"<feed>:<stop_id>"`) and
#'     `order` (the position of the trip in its vehicle's day, from 1);
#'   * `in_service`: `route_id` (`NA` in the rows of all routes together,
#'     which come last), `time` (every `resolution` seconds, from the
#'     multiple of it at or before the first departure of the day to the
#'     last one before the last arrival) and `vehicles` (trips under way
#'     at that time: departure <= time < arrival);
#'   * `summary`, one row per route with trips on the date and a last one
#'     for all routes (`route_id` `NA`): `trips`, `vehicles`,
#'     `peak_vehicles` and `peak_time` (the most trips under way at once,
#'     at any time and not only at those of `in_service`, and the first
#'     time there are that many), `vehicle_hours` (hours on trips) and
#'     `layover_hours` (hours the vehicles stand between two of their
#'     trips).
#'
#'   A network without public transport, or a date without service, gives
#'   tables without rows. `r doc_output_class()`
#' @family network functions
#' @export
#' @examples
#' data_path <- system.file("extdata/spo", package = "peabiru")
#' network <- build_network(data_path, n_threads = 2)
#' fleet <- transit_vehicles(network, "2019-05-13")
#' head(fleet$summary)
#' head(fleet$blocks)
#' # vehicles of all routes on a trip, every half hour
#' all <- fleet$in_service[is.na(fleet$in_service$route_id), ]
#' head(all[all$time %% 1800 == 0, ])
#'
#' # terminals within 300 metres of each other as one place
#' near <- transit_vehicles(network, "2019-05-13", terminal_radius = 300)
#' tail(near$summary, 1)
transit_vehicles <- function(network,
                             date,
                             layover = 0,
                             resolution = 300,
                             terminal_radius = 0) {
  kind <- output_class()
  assert_network(network)
  day <- supply_date(date)
  assert_count(layover, "layover")
  assert_count(resolution, "resolution", positive = TRUE)
  assert_number(terminal_radius, "terminal_radius", lower = 0, finite = TRUE)
  res <- rs_transit_vehicles(network$ptr, day, as.integer(layover),
                             as.integer(resolution), as.numeric(terminal_radius))
  out <- lapply(res, new_df)
  as_output_list(out, kind, names(out))
}
