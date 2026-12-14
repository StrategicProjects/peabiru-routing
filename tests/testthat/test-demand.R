# A table of demand between the sample points: the pairs (i, j) kept by a
# fixed rule, with trips in eighths.
demand_fixture <- function(points, keep = 5L) {
  n <- nrow(points)
  g <- expand.grid(i = seq_len(n), j = seq_len(n))
  g <- g[g$i != g$j & (g$i * 7L + g$j * 3L) %% keep == 0L, ]
  data.frame(from_id = points$id[g$i], to_id = points$id[g$j],
             trips = ((g$i + 2L * g$j) %% 9L) + 0.5 + (g$i %% 8L) / 8,
             stringsAsFactors = FALSE)
}

assign_fixture <- function(demand, points = fixture_points(), ...) {
  args <- list(fixture_network(), demand, points, points, ...)
  if (is.null(args$departure_datetime)) args$departure_datetime <- departure
  if (is.null(args$time_window)) args$time_window <- 20L
  if (is.null(args$n_threads)) args$n_threads <- 2
  do.call(assign_demand, args)
}

test_that("assign_demand gives four tables that add up", {
  points <- fixture_points()
  demand <- demand_fixture(points)
  x <- assign_fixture(demand)
  expect_identical(names(x), c("segments", "stops", "routes", "pairs"))
  for (t in x) expect_identical(class(t), c("tbl_df", "tbl", "data.frame"))
  expect_identical(vapply(x$segments, typeof, ""), c(
    pattern = "integer", route_id = "character", direction_id = "integer",
    stop_sequence = "integer", from_stop_id = "character", to_stop_id = "character",
    load = "double"
  ))
  expect_identical(vapply(x$stops, typeof, ""), c(
    stop_id = "character", boardings = "double", alightings = "double",
    transfers_in = "double", first_boardings = "double"
  ))
  expect_identical(vapply(x$routes, typeof, ""), c(
    route_id = "character", direction_id = "integer", boardings = "double",
    passenger_km = "double", passenger_hours = "double", max_load = "double",
    max_load_from_stop_id = "character", max_load_to_stop_id = "character"
  ))
  expect_identical(vapply(x$pairs, typeof, ""), c(
    from_id = "character", to_id = "character", trips = "double", assigned = "double",
    direct = "double", unassigned = "double", travel_time = "double", rides = "double",
    wait_time = "double", walk_time = "double", ride_time = "double"
  ))
  p <- x$pairs
  # one row per row of the demand, in its order
  expect_identical(p$from_id, demand$from_id)
  expect_identical(p$to_id, demand$to_id)
  expect_identical(p$trips, demand$trips)
  expect_gt(sum(p$assigned), 0)
  expect_gt(nrow(x$segments), 10L)
  # the sums
  expect_equal(p$assigned + p$direct + p$unassigned, p$trips, tolerance = 1e-12)
  expect_equal(sum(x$stops$first_boardings), sum(p$assigned), tolerance = 1e-9)
  expect_equal(x$stops$first_boardings + x$stops$transfers_in, x$stops$boardings,
               tolerance = 1e-9)
  expect_equal(sum(x$stops$boardings), sum(x$stops$alightings), tolerance = 1e-9)
  expect_equal(sum(x$stops$boardings), sum(x$routes$boardings), tolerance = 1e-9)
  expect_equal(sum(x$stops$boardings), sum(p$rides * p$assigned, na.rm = TRUE),
               tolerance = 1e-9)
  expect_true(all(x$segments$load > 0))
  none <- p$assigned == 0
  means <- c("travel_time", "rides", "wait_time", "walk_time", "ride_time")
  expect_true(all(is.na(unlist(p[none, means]))))
  expect_false(anyNA(unlist(p[!none, means])))
  expect_equal((p$wait_time + p$walk_time + p$ride_time)[!none], p$travel_time[!none],
               tolerance = 1e-9)
  # the segments are those of transit_patterns(), between the stops they name
  ps <- transit_patterns(fixture_network())$pattern_stops
  key <- function(pattern, seq) paste(pattern, seq)
  at <- match(key(x$segments$pattern, x$segments$stop_sequence),
              key(ps$pattern, ps$stop_sequence))
  expect_false(anyNA(at))
  expect_identical(ps$stop_id[at], x$segments$from_stop_id)
  expect_identical(ps$stop_id[at + 1L], x$segments$to_stop_id)
  expect_identical(ps$pattern[at + 1L], x$segments$pattern)
  expect_false(is.unsorted(at, strictly = TRUE))
  # along a pattern: the load after a stop is the load before it plus the
  # boardings less the alightings there; with one pattern at a stop, those
  # of the stop table
  load <- numeric(nrow(ps))
  load[at] <- x$segments$load
  expect_true(all(load[!c(ps$pattern[-1L] == ps$pattern[-nrow(ps)], FALSE)] == 0))
})

test_that("assign_demand does not depend on threads, and doubles and splits", {
  points <- fixture_points()
  demand <- demand_fixture(points, keep = 4L)
  local_output("data.frame")
  one <- assign_fixture(demand, n_threads = 1)
  expect_identical(assign_fixture(demand, n_threads = 2), one)
  expect_identical(assign_fixture(demand, n_threads = 8), one)
  twice <- assign_fixture(transform(demand, trips = trips * 2))
  expect_identical(twice$segments$load, one$segments$load * 2)
  expect_identical(twice$stops$boardings, one$stops$boardings * 2)
  expect_identical(twice$stops$transfers_in, one$stops$transfers_in * 2)
  expect_identical(twice$routes$passenger_hours, one$routes$passenger_hours * 2)
  expect_identical(twice$routes$max_load, one$routes$max_load * 2)
  expect_identical(twice$pairs$assigned, one$pairs$assigned * 2)
  expect_identical(twice$pairs$travel_time, one$pairs$travel_time)
  expect_identical(twice$routes$max_load_from_stop_id, one$routes$max_load_from_stop_id)
  # the demand in two parts
  half <- seq_len(nrow(demand)) <= nrow(demand) %/% 2L
  a <- assign_fixture(demand[half, ])
  b <- assign_fixture(demand[!half, ])
  both <- rbind(a$segments, b$segments)
  sums <- tapply(both$load, paste(both$pattern, both$stop_sequence), sum)
  expect_equal(as.numeric(sums[paste(one$segments$pattern, one$segments$stop_sequence)]),
               one$segments$load, tolerance = 1e-12)
  expect_identical(length(sums), nrow(one$segments))
  expect_identical(rbind(a$pairs, b$pairs), one$pairs)
})

test_that("assign_demand shares the demand by frequency", {
  points <- fixture_points()
  demand <- demand_fixture(points, keep = 4L)
  local_output("data.frame")
  by_timetable <- assign_fixture(demand, n_threads = 1)
  x <- assign_fixture(demand, method = "frequency_share", n_threads = 1)
  # the same tables, columns and types
  expect_identical(names(x), names(by_timetable))
  for (t in names(x)) {
    expect_identical(vapply(x[[t]], typeof, ""), vapply(by_timetable[[t]], typeof, ""))
  }
  expect_gt(nrow(x$segments), 10L)
  expect_false(identical(x$segments, by_timetable$segments))
  p <- x$pairs
  expect_identical(p[, c("from_id", "to_id", "trips")],
                   by_timetable$pairs[, c("from_id", "to_id", "trips")])
  # every pair is whole in one of the three
  expect_true(all((p$assigned == p$trips) + (p$direct == p$trips) +
                    (p$unassigned == p$trips) == 1L))
  expect_identical(is.na(p$travel_time), p$assigned == 0)
  some <- p[p$assigned > 0, ]
  expect_equal(some$wait_time + some$walk_time + some$ride_time, some$travel_time,
               tolerance = 1e-12)
  expect_true(all(some$rides >= 1 & some$rides <= 3 + 1e-9))
  expect_true(all(some$wait_time > 1))
  # the sums
  expect_equal(sum(x$stops$first_boardings), sum(p$assigned), tolerance = 1e-9)
  expect_equal(x$stops$first_boardings + x$stops$transfers_in, x$stops$boardings,
               tolerance = 1e-9)
  expect_equal(sum(x$stops$boardings), sum(x$stops$alightings), tolerance = 1e-9)
  expect_equal(sum(x$stops$boardings), sum(x$routes$boardings), tolerance = 1e-9)
  expect_equal(sum(x$stops$boardings), sum(p$rides * p$assigned, na.rm = TRUE),
               tolerance = 1e-9)
  # threads, and twice the demand
  expect_identical(assign_fixture(demand, method = "frequency_share", n_threads = 8), x)
  twice <- assign_fixture(transform(demand, trips = trips * 2), method = "frequency_share")
  expect_identical(twice$segments$load, x$segments$load * 2)
  expect_identical(twice$routes$passenger_hours, x$routes$passenger_hours * 2)
  expect_identical(twice$pairs$travel_time, x$pairs$travel_time)
  # waits of a whole headway never make a pair faster, nor do fewer rides
  random <- assign_fixture(demand, method = "frequency_share", wait_factor = 1)
  both <- !is.na(random$pairs$travel_time) & !is.na(p$travel_time)
  expect_true(all(random$pairs$travel_time[both] > p$travel_time[both]))
  one_ride <- assign_fixture(demand, method = "frequency_share", max_rides = 1)
  both <- !is.na(one_ride$pairs$travel_time)
  expect_true(all(one_ride$pairs$rides[both] == 1))
  expect_true(all(one_ride$pairs$travel_time[both] >= p$travel_time[both] - 1e-9))
})

test_that("assign_demand counts walkers and trips out of reach", {
  points <- fixture_points()
  demand <- demand_fixture(points, keep = 3L)
  x <- assign_fixture(demand, max_walk_time = 8, max_trip_duration = 25L)
  p <- x$pairs
  expect_gt(sum(p$unassigned), 0)
  expect_gt(sum(p$direct), 0)
  expect_equal(p$assigned + p$direct + p$unassigned, p$trips, tolerance = 1e-12)
  # nobody rides: the tables of passengers have no rows, and their columns
  walkers <- as.data.frame(p[p$assigned == 0, c("from_id", "to_id", "trips")])
  y <- assign_fixture(walkers, max_walk_time = 8, max_trip_duration = 25L)
  expect_identical(c(nrow(y$segments), nrow(y$stops), nrow(y$routes)), c(0L, 0L, 0L))
  expect_identical(names(y$segments), names(x$segments))
  expect_identical(vapply(y$routes, typeof, ""), vapply(x$routes, typeof, ""))
  expect_true(all(y$pairs$assigned == 0))
  # no trips: a row of zeros; no rows: tables without rows
  zero <- assign_fixture(transform(demand[1:3, ], trips = 0))
  expect_identical(zero$pairs$unassigned, c(0, 0, 0))
  expect_true(all(is.na(zero$pairs$travel_time)))
  empty <- assign_fixture(demand[0, ])
  expect_identical(nrow(empty$pairs), 0L)
  expect_identical(names(empty$pairs), names(x$pairs))
  # a point without coordinates is not routed: its demand is unassigned
  lost <- points
  lost$lat[1] <- NA
  d <- data.frame(from_id = lost$id[c(1, 6)], to_id = lost$id[c(10, 1)], trips = c(3, 4))
  w <- capture_warnings(r <- assign_fixture(d, points = lost))
  expect_length(w, 2L)
  expect_match(w, "missing lon/lat", all = TRUE)
  expect_identical(r$pairs$unassigned, c(3, 4))
})

test_that("assign_demand checks its arguments", {
  points <- fixture_points()
  demand <- demand_fixture(points)[1:20, ]
  expect_error(assign_fixture(demand, method = "capacity"),
               "\"shortest\" or \"frequency_share\"")
  expect_error(assign_fixture(demand, wait_factor = 1), "method = \"frequency_share\"")
  expect_error(assign_fixture(demand, method = "frequency_share", wait_factor = 0),
               "'wait_factor'")
  expect_error(assign_fixture(demand, method = "frequency_share", wait_factor = "a"),
               "'wait_factor'")
  expect_error(assign_fixture(demand, method = "frequency_share", max_rides = 9),
               "at most 8")
  expect_error(assign_fixture(demand, method = 1), "'method'")
  expect_error(assign_fixture(demand, mode = "WALK"), "alone")
  expect_error(assign_demand(fixture_network(), demand, points, points),
               "departure_datetime")
  expect_error(assign_fixture(as.list(demand)), "'demand' must be a 'data.frame'")
  expect_error(assign_fixture(demand[, c("from_id", "to_id")]), "missing elements \\{'trips'\\}")
  expect_error(assign_fixture(transform(demand, trips = "many")), "demand\\$trips")
  for (bad in c(-1, NA, Inf)) {
    d <- demand
    d$trips[5] <- bad
    expect_error(assign_fixture(d), "row 5 is not")
  }
  d <- demand
  d$to_id[3] <- "nowhere"
  expect_error(
    assign_fixture(d),
    "'demand$to_id' has 1 id(s) that are not in 'destinations$id': \"nowhere\".",
    fixed = TRUE
  )
  d <- demand
  d$from_id[3] <- NA
  expect_error(assign_fixture(d), "demand\\$from_id")
  expect_error(assign_fixture(rbind(demand, demand[4, ])), "more than once (row 21)",
               fixed = TRUE)
  expect_error(assign_fixture(demand, time_window = 0L), "time_window")
  expect_error(assign_fixture(demand, max_rides = 0), "max_rides")
  expect_error(
    assign_fixture(demand, departure_datetime = as.POSIXct("2031-01-01 08:00:00",
                                                           tz = "America/Sao_Paulo")),
    "no transit services"
  )
  # ids that are numbers or factors are matched as text, as the points' are
  numbered <- transform(points, id = seq_len(nrow(points)))
  d <- data.frame(from_id = 1:2, to_id = factor(c(21, 22)), trips = c(1, 2))
  w <- capture_warnings(r <- assign_fixture(d, points = numbered))
  expect_match(w, "forcefully cast", all = TRUE)
  expect_identical(r$pairs$from_id, c("1", "2"))
  expect_identical(r$pairs$to_id, c("21", "22"))
})

test_that("assign_demand returns the class of options(peabiru.output = )", {
  points <- fixture_points()
  demand <- demand_fixture(points)[1:30, ]
  tb <- assign_fixture(demand)
  local_output("data.frame")
  df <- assign_fixture(demand)
  for (n in names(df)) {
    expect_identical(class(df[[n]]), "data.frame")
    expect_identical(as.data.frame(tb[[n]]), df[[n]])
  }
  skip_if_not_installed("data.table")
  local_output("data.table")
  dt <- assign_fixture(demand)
  for (n in names(dt)) {
    expect_s3_class(dt[[n]], "data.table")
    expect_identical(as.data.frame(dt[[n]]), df[[n]])
  }
})

test_that("assign_demand gives the load of each trip with by_trip = TRUE", {
  points <- fixture_points()
  demand <- demand_fixture(points)
  x <- assign_fixture(demand)
  y <- assign_fixture(demand, by_trip = TRUE)
  expect_identical(names(y), c("segments", "stops", "routes", "pairs", "trips"))
  # the other tables are the same
  expect_identical(y[1:4], x)
  t <- y$trips
  expect_identical(vapply(t, typeof, ""), c(
    pattern = "integer", route_id = "character", direction_id = "integer",
    trip_id = "character", frequency_start = "integer", stop_sequence = "integer",
    from_stop_id = "character", to_stop_id = "character", departure = "integer",
    load = "double"
  ))
  expect_true(all(t$load > 0))
  # summed over the trips, the segments
  s <- stats::aggregate(load ~ pattern + stop_sequence, data = as.data.frame(t), FUN = sum)
  s <- s[order(s$pattern, s$stop_sequence), ]
  expect_identical(s$pattern, x$segments$pattern)
  expect_identical(s$stop_sequence, x$segments$stop_sequence)
  expect_equal(s$load, x$segments$load, tolerance = 1e-9)
  # the trips join to the timetable: the departure is the stop time
  tp <- transit_patterns(fixture_network(), stop_times = TRUE)
  j <- merge(as.data.frame(t), as.data.frame(tp$stop_times),
             by = c("pattern", "trip_id", "stop_sequence"), suffixes = c("", ".st"))
  expect_identical(nrow(j), nrow(t))
  expect_identical(j$departure, j$departure.st)
  tr <- as.data.frame(tp$trips)
  k <- match(paste(t$pattern, t$trip_id), paste(tr$pattern, tr$trip_id))
  expect_false(anyNA(k))
  expect_identical(t$direction_id, tr$direction_id[k])
  expect_identical(is.na(t$frequency_start), !tr$frequency[k])
  f <- as.data.frame(tp$frequencies)
  fr <- !is.na(t$frequency_start)
  expect_true(any(fr))
  expect_true(all(paste(t$pattern, t$trip_id, t$frequency_start)[fr] %in%
                    paste(f$pattern, f$trip_id, f$start)))
  # the threads change nothing
  expect_identical(assign_fixture(demand, by_trip = TRUE, n_threads = 1), y)
  # not with frequency_share
  expect_error(assign_fixture(demand, method = "frequency_share", by_trip = TRUE),
               "'by_trip' is an argument of method = \"shortest\"", fixed = TRUE)
  expect_error(assign_fixture(demand, by_trip = NA), "'by_trip'")
})

test_that("assign_demand gives the load against the capacity of the vehicles", {
  points <- fixture_points()
  demand <- demand_fixture(points, 4L)
  plain <- assign_fixture(demand, by_trip = TRUE)
  x <- assign_fixture(demand, by_trip = TRUE, capacity = 80)
  cap2 <- c("capacity", "load_factor")
  cap3 <- c("max_load_factor", "max_load_factor_from_stop_id", "max_load_factor_to_stop_id")
  expect_identical(names(x$segments), c(names(plain$segments), cap2))
  expect_identical(names(x$trips), c(names(plain$trips), cap2))
  expect_identical(names(x$routes), c(names(plain$routes), cap3))
  expect_identical(x$stops, plain$stops)
  expect_identical(x$pairs, plain$pairs)
  expect_identical(x$segments[names(plain$segments)], plain$segments)
  expect_identical(x$trips[names(plain$trips)], plain$trips)
  expect_identical(x$routes[names(plain$routes)], plain$routes)
  expect_identical(vapply(x$routes[cap3], typeof, ""),
                   c(max_load_factor = "double", max_load_factor_from_stop_id = "character",
                     max_load_factor_to_stop_id = "character"))
  s <- x$segments
  expect_false(anyNA(s$capacity))
  expect_identical(s$load_factor, s$load / s$capacity)
  expect_true(all(x$trips$capacity >= 80 - 1e-9))
  sums <- tapply(x$trips$capacity, paste(x$trips$pattern, x$trips$stop_sequence), sum)
  expect_equal(as.vector(sums[paste(s$pattern, s$stop_sequence)]), s$capacity, tolerance = 1e-12)
  two <- assign_fixture(demand, capacity = 160)
  expect_identical(two$segments$load_factor, s$load_factor / 2)
  # a table: a route in its direction, the trains by mode; the others without
  r0 <- x$routes[1, ]
  table <- data.frame(route_id = c(r0$route_id, NA), direction_id = c(r0$direction_id, NA),
                      mode = c(NA, "rail"), capacity = c(40, 1500))
  y <- assign_fixture(demand, capacity = table)
  own <- y$segments$route_id == r0$route_id & y$segments$direction_id %in% r0$direction_id
  expect_false(anyNA(y$segments$capacity[own]))
  expect_true(anyNA(y$segments$capacity))
  expect_true(anyNA(y$routes$max_load_factor))
  expect_true(all(is.na(y$routes$max_load_factor_from_stop_id[is.na(y$routes$max_load_factor)])))
  # frequency_share: as many vehicles as departures in the window
  fs <- assign_fixture(demand, method = "frequency_share", capacity = 80)
  expect_identical(fs$segments$load_factor, fs$segments$load / fs$segments$capacity)
})

test_that("assign_demand takes the capacity as a limit", {
  points <- fixture_points()
  demand <- demand_fixture(points, 4L)
  plain <- assign_fixture(demand, by_trip = TRUE, capacity = 5)
  x <- assign_fixture(demand, by_trip = TRUE, capacity = 5, capacity_limit = TRUE)
  for (t in c("segments", "stops", "routes", "trips")) {
    expect_identical(names(x[[t]]),
                     c(names(plain[[t]]), "denied_boardings", "denied_travellers"))
    expect_identical(typeof(x[[t]]$denied_boardings), "double")
    expect_identical(typeof(x[[t]]$denied_travellers), "double")
    # each traveller refused counted once: never more than the refusals
    b <- x[[t]]$denied_boardings
    v <- x[[t]]$denied_travellers
    expect_true(all(v <= b * (1 + 1e-12) + 1e-12))
    expect_identical(v == 0, b == 0)
  }
  expect_gte(sum(x$stops$denied_travellers), sum(x$pairs$denied) * (1 - 1e-12))
  expect_identical(names(x$pairs), c(names(plain$pairs), "denied", "not_served", "extra_time"))
  total <- sum(x$stops$denied_boardings)
  expect_gt(total, 0)
  for (t in c("segments", "routes", "trips")) {
    expect_equal(sum(x[[t]]$denied_boardings), total, tolerance = 1e-9)
  }
  expect_true(all(x$segments$load_factor <= 1 + 1e-9))
  expect_true(all(x$trips$load_factor <= 1 + 1e-9))
  p <- x$pairs
  expect_true(all(p$not_served <= p$denied + 1e-9))
  expect_true(all(p$denied <= p$assigned + 1e-9))
  never <- p$denied == 0
  expect_true(all(p$extra_time[never & p$assigned > 0] == 0))
  cols <- c("from_id", "to_id", "trips", "assigned", "direct", "unassigned", "travel_time")
  expect_equal(as.data.frame(p[never, cols]), as.data.frame(plain$pairs[never, cols]),
               tolerance = 1e-9)
  served <- p$assigned - p$not_served > 1e-9
  expect_true(all(p$extra_time[served] >= -1e-9))
  expect_equal(p$wait_time[served] + p$walk_time[served] + p$ride_time[served],
               p$travel_time[served], tolerance = 1e-9)
  # the threads change nothing
  expect_identical(assign_fixture(demand, by_trip = TRUE, capacity = 5,
                                  capacity_limit = TRUE, n_threads = 1), x)
  # a limit nobody reaches: the tables without it, the new columns at 0
  big <- assign_fixture(demand, capacity = 1e12, capacity_limit = TRUE)
  huge <- assign_fixture(demand, capacity = 1e12)
  # (the capacity of a period counts whole vehicles in both)
  for (t in c("segments", "stops", "routes")) {
    expect_true(all(big[[t]]$denied_boardings == 0))
    expect_true(all(big[[t]]$denied_travellers == 0))
    expect_identical(big[[t]][names(huge[[t]])], huge[[t]])
  }
  vehicles <- plain$trips$capacity / 5
  expect_equal(vehicles, round(vehicles), tolerance = 1e-12)
  expect_identical(big$pairs[names(huge$pairs)], huge$pairs)
  # the checks
  expect_error(assign_fixture(demand, capacity_limit = TRUE), "give 'capacity'")
  expect_error(assign_fixture(demand, method = "frequency_share", capacity = 80,
                              capacity_limit = TRUE),
               "'capacity_limit' is an argument of method = \"shortest\"", fixed = TRUE)
  expect_error(assign_fixture(demand, capacity = 80, capacity_limit = NA), "'capacity_limit'")
})

test_that("assign_demand checks the capacity", {
  points <- fixture_points()
  demand <- demand_fixture(points)[1:20, ]
  r <- assign_fixture(demand)$routes$route_id[1]
  for (bad in list(0, -1, NaN, Inf)) {
    expect_error(assign_fixture(demand, capacity = bad), "positive finite number")
  }
  for (bad in list("80", TRUE, c(80, 90))) {
    expect_error(assign_fixture(demand, capacity = bad), "'capacity'")
  }
  tab <- function(...) data.frame(..., stringsAsFactors = FALSE)
  expect_error(assign_fixture(demand, capacity = tab(route_id = r, cap = 1)),
               "extra elements \\{'cap'\\}")
  expect_error(assign_fixture(demand, capacity = tab(route_id = r)), "must include 'capacity'")
  expect_error(assign_fixture(demand, capacity = tab(route_id = character(0),
                                                     capacity = double(0))),
               "at least 1 row")
  expect_error(assign_fixture(demand, capacity = tab(route_id = r, capacity = 0)),
               "row 1 is not")
  expect_error(assign_fixture(demand, capacity = tab(route_id = r, capacity = "a")),
               "capacity\\$capacity")
  expect_error(assign_fixture(demand, capacity = tab(mode = "PLANE", capacity = 1)),
               "row 1 is 'PLANE'")
  expect_error(assign_fixture(demand, capacity = tab(route_id = r, direction_id = 2,
                                                     capacity = 1)),
               "0, 1 or missing")
  expect_error(assign_fixture(demand, capacity = tab(route_id = r, mode = "BUS",
                                                     capacity = 1)),
               "row 1 has both")
  expect_error(assign_fixture(demand, capacity = tab(route_id = NA, capacity = 1)),
               "row 1 has neither")
  expect_error(assign_fixture(demand, capacity = tab(mode = "BUS", direction_id = 0,
                                                     capacity = 1)),
               "both directions")
  expect_error(assign_fixture(demand, capacity = tab(mode = c("BUS", "bus"),
                                                     capacity = c(1, 2))),
               "row 2 repeats")
  expect_error(assign_fixture(demand, capacity = tab(route_id = "nowhere", capacity = 1)),
               "route_id 'nowhere' is not a route of the network")
})
