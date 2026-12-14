# trip_options(): the multi-criteria trip planner.
# The core checks the search against an exhaustive enumeration; these check
# the R side: columns, types, the merge over the window, the legs, the
# limits and the argument checks.

trip_fares <- local({
  fares <- NULL
  function() {
    if (is.null(fares)) {
      fares <<- setup_fare_structure(fixture_network(), base_fare = 4.4)
      fares$transfer_time_allowance <<- 60
      fares$fares_per_transfer$fare <<- 6
    }
    fares
  }
})

test_that("options have their columns, types and order", {
  pts <- fixture_points()
  r <- trip_options(fixture_network(), pts[1:4, ], pts[5:8, ],
                    departure_datetime = departure, time_window = 5L,
                    fare_structure = trip_fares(), itineraries = FALSE,
                    by_departure = TRUE, n_threads = 2)
  expect_identical(names(r), c("options", "departures"))
  o <- r$options
  expect_identical(names(o), c(
    "from_id", "to_id", "option", "total_time", "fare", "transfers", "walk_time",
    "departure_time", "arrival_time", "n_departures", "first_departure",
    "last_departure", "description"
  ))
  expect_true(nrow(o) >= 4)
  expect_type(o$option, "integer")
  expect_type(o$transfers, "integer")
  expect_type(o$n_departures, "integer")
  expect_type(o$total_time, "double")
  # options numbered from 1 in each pair, ordered by total time
  for (k in split(o, paste(o$from_id, o$to_id))) {
    expect_identical(k$option, seq_len(nrow(k)))
    expect_false(is.unsorted(k$total_time))
  }
  expect_true(all(o$n_departures >= 1L & o$n_departures <= 5L))
  expect_true(all(o$first_departure <= o$departure_time &
                    o$departure_time <= o$last_departure))
  # every minute's frontier: each option at n_departures minutes
  d <- r$departures
  expect_identical(names(d), c("from_id", "to_id", "option", "departure_time",
                               "arrival_time", "total_time"))
  n <- table(paste(d$from_id, d$to_id, d$option))
  expect_identical(as.integer(n[paste(o$from_id, o$to_id, o$option)]), o$n_departures)
  # the option's own minute is its best
  best <- merge(o, d, by = c("from_id", "to_id", "option"))
  expect_true(all(best$total_time.x <= best$total_time.y))
})

test_that("no option of a minute dominates another of the same minute", {
  pts <- fixture_points()
  r <- trip_options(fixture_network(), pts[c(1, 3, 9), ], pts[c(20, 25, 27), ],
                    departure_datetime = departure, time_window = 3L,
                    fare_structure = trip_fares(), itineraries = FALSE,
                    by_departure = TRUE, n_threads = 2)
  v <- merge(r$departures, r$options[, c("from_id", "to_id", "option", "fare",
                                         "transfers", "walk_time")])
  # minutes have one decimal place: a dominates b for sure only where its
  # rounded minutes are smaller (fares and transfers are exact)
  for (g in split(v, paste(v$from_id, v$to_id, v$departure_time))) {
    m <- as.matrix(g[, c("total_time", "walk_time", "fare", "transfers")])
    for (a in seq_len(nrow(m))) for (b in seq_len(nrow(m))) {
      expect_false(all(m[a, 1:2] < m[b, 1:2]) && all(m[a, 3:4] <= m[b, 3:4]))
    }
  }
})

test_that("the legs are those of detailed_itineraries() and add up", {
  skip_if_not_installed("sf")
  pts <- fixture_points()
  r <- trip_options(fixture_network(), pts[2:4, ], pts[10:12, ],
                    departure_datetime = departure, time_window = 2L,
                    fare_structure = trip_fares(), n_threads = 2)
  it <- r$itineraries
  expect_s3_class(it, "sf")
  expect_identical(names(it), c(
    "from_id", "to_id", "option", "segment", "mode", "cumulative_fare",
    "segment_duration", "wait", "distance", "route", "geometry"
  ))
  expect_identical(sf::st_crs(it), sf::st_crs(4326))
  legs <- sf::st_drop_geometry(it)
  key <- paste(legs$from_id, legs$to_id, legs$option)
  okey <- paste(r$options$from_id, r$options$to_id, r$options$option)
  expect_setequal(unique(key), okey)
  # minutes on foot and the last cumulative fare (one decimal place apart
  # at most per leg in the minutes)
  walk <- tapply(ifelse(legs$mode == "WALK", legs$segment_duration, 0), key, sum)
  expect_true(all(abs(walk[okey] - r$options$walk_time) <= 0.05 * table(key)[okey] + 1e-9))
  last_fare <- tapply(legs$cumulative_fare, key, function(x) x[length(x)])
  expect_equal(as.vector(last_fare[okey]), r$options$fare)
  rides <- tapply(legs$route != "", key, sum)
  expect_identical(as.integer(pmax(rides[okey] - 1, 0)), r$options$transfers)

  df <- trip_options(fixture_network(), pts[2:4, ], pts[10:12, ],
                     departure_datetime = departure, time_window = 2L,
                     fare_structure = trip_fares(), drop_geometry = TRUE, n_threads = 2)
  expect_identical(class(df$itineraries), c("tbl_df", "tbl", "data.frame"))
  expect_identical(df$itineraries, legs)
  expect_identical(df$options, r$options)
})

test_that("criteria, limits and threads", {
  pts <- fixture_points()
  call <- function(...) {
    trip_options(fixture_network(), pts[1:3, ], pts[7:9, ],
                 departure_datetime = departure, time_window = 3L,
                 itineraries = FALSE, ...)$options
  }
  # without a fare structure there is no fare column
  a <- call(n_threads = 1)
  expect_false("fare" %in% names(a))
  expect_identical(call(n_threads = several_threads()), a)
  # time only: the fastest trip of the window, as with more criteria
  t <- call(criteria = "TIME")
  fastest <- function(x) tapply(x$total_time, paste(x$from_id, x$to_id), min)
  expect_identical(fastest(t), fastest(a))
  # a shorter trip limit only filters (with the time criterion)
  s <- call(max_trip_duration = 40L, by_departure = FALSE)
  expect_true(all(s$total_time <= 40))
  f <- call(fare_structure = trip_fares(), max_fare = 4.4)
  expect_true(all(f$fare <= 4.4))
  expect_true(nrow(call(max_options = 1)) <= 3)
  expect_error(call(criteria = "FARE"), "needs a `fare_structure`")
  expect_error(call(criteria = c("TIME", "SPEED")), "criteria")
  expect_error(call(criteria = character()), "criteria")
  expect_error(call(max_options = 0), "max_options")
  # exact walking keeps as many options or more
  expect_true(nrow(call(walk_resolution = 1)) >= nrow(a))
  expect_error(call(walk_resolution = 0), "walk_resolution")
  expect_error(call(max_fare = 3), "max_fare")
})

test_that("street-only options and output_dir", {
  pts <- fixture_points()
  w <- trip_options(fixture_network(), pts[1:2, ], pts[3:4, ], mode = "WALK",
                    departure_datetime = departure, time_window = 2L,
                    drop_geometry = TRUE)
  expect_true(all(w$options$description == "WALK"))
  expect_true(all(w$options$n_departures == 2L))
  expect_identical(w$options$walk_time, w$options$total_time)
  dir <- tempfile()
  dir.create(dir)
  expect_identical(
    trip_options(fixture_network(), pts[1:2, ], pts[3:4, ],
                 departure_datetime = departure, time_window = 2L,
                 drop_geometry = TRUE, output_dir = dir),
    dir
  )
  files <- list.files(dir)
  expect_length(files, 2)
  x <- read.csv(file.path(dir, files[1]))
  expect_true(all(c("option", "total_time", "segment", "mode") %in% names(x)))
})

ride_columns <- c("trip_id", "pattern", "direction_id", "board_stop_id", "alight_stop_id",
                  "board_stop_sequence", "alight_stop_sequence")

test_that("ride_details names the trip, the pattern and the stops of each ride", {
  net <- fixture_network()
  pts <- fixture_points()
  run <- function(...) {
    trip_options(net, pts[1:6, ], pts[12:17, ], departure_datetime = departure,
                 time_window = 5, n_threads = 2, ...)
  }
  plain <- run(drop_geometry = TRUE)
  x <- run(drop_geometry = TRUE, ride_details = TRUE)
  legs <- x$itineraries
  at <- match("route", names(legs))
  expect_identical(names(legs)[at + 1:7], ride_columns)
  # nothing else changes
  expect_identical(x$options, plain$options)
  expect_identical(legs[setdiff(names(legs), ride_columns)], plain$itineraries)
  expect_identical(vapply(legs[ride_columns], typeof, ""),
                   c(trip_id = "character", pattern = "integer", direction_id = "integer",
                     board_stop_id = "character", alight_stop_id = "character",
                     board_stop_sequence = "integer", alight_stop_sequence = "integer"))
  ride <- !legs$mode %in% c("WALK", "BICYCLE", "CAR")
  expect_true(any(ride))
  expect_true(all(is.na(legs[!ride, ride_columns])))
  expect_false(anyNA(legs[ride, setdiff(ride_columns, "direction_id")]))

  # the rides join the tables: stops, route and ride time
  tables <- transit_patterns(net, stop_times = TRUE)
  r <- legs[ride, ]
  key <- function(pattern, sequence) paste(pattern, sequence)
  ps <- tables$pattern_stops
  at_stop <- function(sequence) match(key(r$pattern, sequence), key(ps$pattern, ps$stop_sequence))
  expect_identical(ps$stop_id[at_stop(r$board_stop_sequence)], r$board_stop_id)
  expect_identical(ps$stop_id[at_stop(r$alight_stop_sequence)], r$alight_stop_id)
  expect_true(all(r$alight_stop_sequence > r$board_stop_sequence))
  expect_identical(tables$patterns$route_id[r$pattern + 1L], r$route)
  expect_identical(tables$patterns$direction_id[r$pattern + 1L], r$direction_id)
  trip <- match(key(r$pattern, r$trip_id), key(tables$trips$pattern, tables$trips$trip_id))
  expect_false(anyNA(trip))
  st <- tables$stop_times
  time_at <- function(sequence, column) {
    st[[column]][match(paste(r$pattern, r$trip_id, sequence),
                       paste(st$pattern, st$trip_id, st$stop_sequence))]
  }
  seconds <- time_at(r$alight_stop_sequence, "arrival") - time_at(r$board_stop_sequence, "departure")
  # (minutes with one decimal place: within 3 seconds)
  expect_true(all(abs(r$segment_duration * 60 - seconds) <= 3.001))
  # shape_dist is NA for a pattern with a stop outside the streets
  along <- ps$shape_dist[at_stop(r$alight_stop_sequence)] -
    ps$shape_dist[at_stop(r$board_stop_sequence)]
  expect_true(sum(!is.na(along)) > 5)
  expect_true(all(abs(r$distance - along) <= 0.501, na.rm = TRUE))

  skip_if_not_installed("sf")
  # with the link ids too, the stop columns appear once
  both <- run(ride_details = TRUE, osm_link_ids = TRUE)$itineraries
  at <- match("route", names(both))
  expect_identical(names(both)[at + 1:10],
                   c(ride_columns, "osm_id_list", "edge_id_list", "geometry"))
  expect_identical(sf::st_drop_geometry(both)[names(legs)], sf::st_drop_geometry(legs)[names(legs)],
                   ignore_attr = TRUE)
  links <- run(osm_link_ids = TRUE)$itineraries
  expect_identical(links$board_stop_id, ifelse(is.na(both$board_stop_id), "", both$board_stop_id))
})

test_that("ride_details in the files of output_dir", {
  net <- fixture_network()
  pts <- fixture_points()
  dir <- file.path(tempdir(), "peabiru-ride-details")
  dir.create(dir)
  on.exit(unlink(dir, recursive = TRUE))
  x <- trip_options(net, pts[1:3, ], pts[12:14, ], departure_datetime = departure,
                    time_window = 3, n_threads = 2, drop_geometry = TRUE, ride_details = TRUE)
  out <- trip_options(net, pts[1:3, ], pts[12:14, ], departure_datetime = departure,
                      time_window = 3, n_threads = 2, drop_geometry = TRUE, ride_details = TRUE,
                      output_dir = dir)
  files <- list.files(dir, full.names = TRUE)
  expect_true(length(files) > 0)
  rows <- do.call(rbind, lapply(files, utils::read.csv, colClasses = "character",
                                na.strings = character()))
  expect_true(all(ride_columns %in% names(rows)))
  expect_identical(sum(nzchar(rows$trip_id)), sum(!is.na(x$itineraries$trip_id)))
  expect_setequal(rows$trip_id[nzchar(rows$trip_id)], stats::na.omit(x$itineraries$trip_id))
  expect_error(trip_options(net, pts[1:3, ], pts[12:14, ], departure_datetime = departure,
                            ride_details = NA), "ride_details")
})
