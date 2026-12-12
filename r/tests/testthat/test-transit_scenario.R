scenario_mods <- function() {
  list(
    scale_frequency("CPTM L07", 2, start = "06:00", end = "10:00"),
    adjust_speed("CPTM L10", 1.2),
    remove_trips("CPTM L11", direction_id = 1)
  )
}

test_that("the constructors describe a modification", {
  m <- scale_frequency(c("A", "B", "A"), 2, direction_id = 1, pattern = c(3, 4),
                       trip_id = "t1", start = "06:00", end = "25:30:15")
  expect_s3_class(m, "peabiru_transit_modification")
  expect_identical(m$type, "scale_frequency")
  expect_identical(m$route_id, c("A", "B"))
  expect_identical(m$direction_id, 1L)
  expect_identical(m$pattern, c(3L, 4L))
  expect_identical(m$trip_id, "t1")
  expect_identical(m$start, 21600L)
  expect_identical(m$end, 91815L)
  expect_identical(m$factor, 2)
  expect_identical(remove_trips("A")$type, "remove_trips")
  expect_true(is.na(remove_trips("A")$factor))
  s <- adjust_speed("A", 1.5, from_stop_id = "f:1", to_stop_id = "f:9")
  expect_identical(c(s$type, s$from_stop_id, s$to_stop_id), c("adjust_speed", "f:1", "f:9"))
  expect_output(print(s), "adjust_speed by 1.5 from f:1 to f:9: route_id A", fixed = TRUE)
  expect_output(print(m), "06:00:00 to 25:30:15", fixed = TRUE)

  expect_error(scale_frequency(character(0), 2), "route_id")
  expect_error(scale_frequency(NA_character_, 2), "route_id")
  expect_error(scale_frequency(7, 2), "route_id")
  expect_error(scale_frequency("A"), "factor")
  expect_error(scale_frequency("A", 0), "positive")
  expect_error(scale_frequency("A", Inf), "positive")
  expect_error(scale_frequency("A", c(1, 2)), "positive")
  expect_error(adjust_speed("A", -1), "positive")
  expect_error(remove_trips("A", direction_id = 2), "direction_id")
  expect_error(remove_trips("A", pattern = -1), "pattern")
  expect_error(remove_trips("A", pattern = 1.5), "pattern")
  expect_error(remove_trips("A", trip_id = 3), "trip_id")
  expect_error(remove_trips("A", start = "6h"), "time of day")
  expect_error(remove_trips("A", end = 3600), "time of day")
  expect_error(remove_trips("A", start = "09:00", end = "09:00"), "before")
  expect_error(adjust_speed("A", 2, from_stop_id = "f:1"), "together")
})

test_that("a scenario gives a new network and leaves the original as it was", {
  local_output("data.frame")
  net <- fixture_network()
  before <- transit_patterns(net)
  supply_before <- transit_supply(net, "2019-05-13")
  sc <- apply_transit_scenario(net, scenario_mods())
  expect_s3_class(sc, "peabiru_network")
  expect_identical(sc$data_path, net$data_path)
  expect_identical(sc$elevation, net$elevation)
  expect_identical(sc$has_tif, net$has_tif)
  expect_identical(transit_patterns(net), before)
  expect_identical(transit_supply(net, "2019-05-13"), supply_before)
  expect_identical(nrow(transit_scenario_summary(net)), 0L)

  s <- transit_scenario_summary(sc)
  expect_identical(vapply(s, typeof, ""), c(
    modification = "integer", type = "character", route_id = "character",
    factor = "double", patterns = "integer", trips_before = "integer",
    trips_after = "integer", departures_before = "double", departures_after = "double"
  ))
  expect_identical(s$modification, 1:3)
  expect_identical(s$type, c("scale_frequency", "adjust_speed", "remove_trips"))
  expect_identical(s$route_id, c("CPTM L07", "CPTM L10", "CPTM L11"))
  expect_identical(s$factor, c(2, 1.2, NA))
  expect_identical(s$patterns, c(2L, 2L, 1L))
  expect_gt(s$departures_after[1], s$departures_before[1])
  expect_identical(s$departures_after[2], s$departures_before[2])
  expect_identical(s$departures_after[3], 0)
  expect_identical(names(transit_scenario_summary(net)), names(s))

  after <- transit_supply(sc, "2019-05-13")
  row <- function(x, route, dir) x[x$route_id == route & x$direction_id == dir, ]
  # headways from 06:00 to 10:00 halved: more trips, and the departures of
  # the summary are those of the two directions
  l07 <- row(after, "CPTM L07", 0)$trips - row(supply_before, "CPTM L07", 0)$trips
  expect_gt(l07, 0L)
  expect_identical(2 * l07, s$departures_after[1] - s$departures_before[1])
  # running time divided by 1.2
  expect_equal(row(after, "CPTM L10", 0)$running_time_median,
               row(supply_before, "CPTM L10", 0)$running_time_median / 1.2)
  expect_identical(row(after, "CPTM L10", 0)$trips, row(supply_before, "CPTM L10", 0)$trips)
  # one direction removed, the other as it was
  expect_identical(nrow(row(after, "CPTM L11", 1)), 0L)
  # (but for the cycle, which no longer has the way back)
  own <- setdiff(names(after), c("cycle_time", "vehicles", "cycle_assumed"))
  expect_identical(row(after, "CPTM L11", 0)[own], row(supply_before, "CPTM L11", 0)[own],
                   ignore_attr = "row.names")
  expect_true(row(after, "CPTM L11", 0)$cycle_assumed)
  # the other routes as they were
  others <- function(x) {
    x <- x[!x$route_id %in% s$route_id, ]
    rownames(x) <- NULL
    x
  }
  expect_identical(others(after), others(supply_before))
  # patterns keep their numbers; one left without trips has no direction
  now <- transit_patterns(sc)$patterns
  expect_identical(now[c("pattern", "route_id", "mode", "n_stops")],
                   before$patterns[c("pattern", "route_id", "mode", "n_stops")])
  empty <- now$n_trips == 0L
  expect_identical(now$route_id[empty], "CPTM L11")
  expect_identical(now$direction_id[!empty], before$patterns$direction_id[!empty])
  expect_identical(now$direction_id[empty], NA_integer_)
})

test_that("a scenario routes, and one that changes nothing routes as the original", {
  local_output("data.frame")
  net <- fixture_network()
  pts <- fixture_points()
  ttm <- function(n) {
    travel_time_matrix(n, pts, pts, mode = c("WALK", "TRANSIT"),
                       departure_datetime = departure, time_window = 30,
                       percentiles = c(25, 50, 75), draws_per_minute = 2, seed = 5,
                       n_threads = 2)
  }
  base <- ttm(net)
  same <- apply_transit_scenario(net, list(scale_frequency("CPTM L07", 1),
                                           adjust_speed("CPTM L10", 1)))
  expect_identical(ttm(same), base)
  expect_identical(transit_patterns(same, stop_times = TRUE),
                   transit_patterns(net, stop_times = TRUE))
  expect_identical(apply_transit_scenario(net, list()), net)

  routes <- unique(transit_patterns(net)$patterns$route_id)
  fast <- apply_transit_scenario(net, adjust_speed(routes, 2))
  quick <- ttm(fast)
  expect_identical(ttm(net), base)
  both <- merge(base, quick, by = c("from_id", "to_id"))
  expect_true(all(both$travel_time_p50.y <= both$travel_time_p50.x))
  expect_true(any(both$travel_time_p50.y < both$travel_time_p50.x))

  none <- apply_transit_scenario(net, remove_trips(routes))
  walk <- travel_time_matrix(net, pts, pts, mode = "WALK", n_threads = 2)
  gone <- travel_time_matrix(none, pts, pts, mode = c("WALK", "TRANSIT"),
                             departure_datetime = departure, n_threads = 2)
  both <- merge(walk, gone, by = c("from_id", "to_id"))
  expect_identical(nrow(both), nrow(gone))
  expect_identical(both$travel_time_p50.x, both$travel_time_p50.y)

  # the other functions take the scenario
  od <- pts[1:6, ]
  it <- suppressMessages(
    detailed_itineraries(fast, od, od[6:1, ], mode = c("WALK", "TRANSIT"),
                         departure_datetime = departure, drop_geometry = TRUE,
                         n_threads = 2)
  )
  expect_gt(nrow(it), 0L)
  op <- trip_options(fast, od, od[6:1, ], departure_datetime = departure,
                     drop_geometry = TRUE, n_threads = 2)
  expect_gt(nrow(op$options), 0L)
})

test_that("scenarios chain, and are saved with the network", {
  local_output("data.frame")
  net <- fixture_network()
  mods <- scenario_mods()
  at_once <- apply_transit_scenario(net, mods)
  steps <- apply_transit_scenario(apply_transit_scenario(net, mods[1:2]), mods[[3]])
  expect_identical(transit_scenario_summary(steps), transit_scenario_summary(at_once))
  expect_identical(transit_patterns(steps, stop_times = TRUE),
                   transit_patterns(at_once, stop_times = TRUE))

  path <- tempfile(fileext = ".network")
  on.exit(unlink(path), add = TRUE)
  save_network(at_once, path)
  loaded <- load_network(path)
  expect_identical(transit_scenario_summary(loaded), transit_scenario_summary(at_once))
  expect_identical(transit_patterns(loaded, stop_times = TRUE),
                   transit_patterns(at_once, stop_times = TRUE))
  expect_identical(transit_supply(loaded, "2019-05-13"), transit_supply(at_once, "2019-05-13"))
  expect_identical(loaded$data_path, net$data_path)
})

test_that("apply_transit_scenario refuses what it cannot apply", {
  net <- fixture_network()
  expect_error(apply_transit_scenario(list(), remove_trips("CPTM L07")), "peabiru_network")
  expect_error(apply_transit_scenario(net, "CPTM L07"), "list of modifications")
  expect_error(apply_transit_scenario(net, list(remove_trips("CPTM L07"), 3)),
               "list of modifications")
  expect_error(apply_transit_scenario(net, remove_trips("nope")),
               "modification 1 (remove_trips): the network has no route with the route_id 'nope'",
               fixed = TRUE)
  expect_error(apply_transit_scenario(net, list(adjust_speed("CPTM L07", 2),
                                                remove_trips("CPTM L07", pattern = 0))),
               "modification 2 (remove_trips)", fixed = TRUE)
  expect_error(apply_transit_scenario(net, remove_trips("CPTM L07", trip_id = "nope")),
               "trip_id")
  expect_error(apply_transit_scenario(net, remove_trips("CPTM L07", start = "03:00",
                                                        end = "03:10")),
               "from 03:00:00 to 03:10:00", fixed = TRUE)
  expect_error(apply_transit_scenario(net, adjust_speed("CPTM L07", 2, from_stop_id = "x:1",
                                                        to_stop_id = "x:2")),
               "stop")
  expect_error(transit_scenario_summary(list()), "peabiru_network")
})
