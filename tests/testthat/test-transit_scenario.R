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
    factor = "double", patterns = "integer", stops_added = "integer",
    trips_before = "integer", trips_after = "integer", departures_before = "double",
    departures_after = "double"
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

# New stops, new routes and trips sent another way

line_stops <- c("spo_gtfs:800016549", "spo_gtfs:800016590", "spo_gtfs:670012731",
                "spo_gtfs:800015053")
line_headways <- data.frame(start = c("06:00", "09:00"), end = c("09:00", "20:00"),
                            headway = c(600, 1200))

scenario_lines <- function() {
  list(
    add_stops(data.frame(stop_id = "new:1", lat = -23.54365, lon = -46.63264,
                         stop_name = "New stop")),
    add_route("N1", c(line_stops[1], "new:1", line_stops[4]), headways = line_headways,
              speed = 20, route_short_name = "N1"),
    reroute("2002-10", line_stops[2], line_stops[3], via = "new:1", times = c(90, 120),
            dwell = 15, start = "12:00", end = "18:00")
  )
}

test_that("the constructors describe new stops, routes and ways", {
  mods <- scenario_lines()
  for (m in mods) expect_s3_class(m, "peabiru_transit_modification")
  stops <- mods[[1]]
  expect_identical(stops$type, "add_stops")
  expect_identical(stops$route_id, character(0))
  expect_identical(stops$stop_id, "new:1")
  expect_identical(c(stops$stop_lat, stops$stop_lon), c(-23.54365, -46.63264))
  expect_identical(stops$stop_name, "New stop")
  expect_identical(add_stops(data.frame(stop_id = "n", lat = 1, lon = 2))$stop_name,
                   character(0))
  line <- mods[[2]]
  expect_identical(line$type, "add_route")
  expect_identical(line$route_id, "N1")
  expect_identical(line$stop_id, c(line_stops[1], "new:1", line_stops[4]))
  expect_identical(line$headway_start, c(21600L, 32400L))
  expect_identical(line$headway_end, c(32400L, 72000L))
  expect_identical(line$headway, c(600L, 1200L))
  expect_identical(line$speed, 20)
  expect_null(line$times)
  expect_identical(line$dwell, 0L)
  expect_identical(line$mode, "BUS")
  expect_identical(line$route_short_name, "N1")
  expect_true(is.na(line$service_id))
  way <- mods[[3]]
  expect_identical(way$type, "reroute")
  expect_identical(c(way$from_stop_id, way$to_stop_id), line_stops[2:3])
  expect_identical(way$stop_id, "new:1")
  expect_identical(way$times, c(90L, 120L))
  expect_true(is.na(way$speed))
  expect_identical(way$dwell, 15L)
  expect_identical(c(way$start, way$end), c(43200L, 64800L))
  expect_output(print(stops), "add_stops: 1 stops", fixed = TRUE)
  expect_output(print(line), "add_route: 3 stops, 2 periods, 20 km/h: route_id N1",
                fixed = TRUE)
  expect_output(print(way), "reroute from spo_gtfs:800016590 to spo_gtfs:670012731 via new:1",
                fixed = TRUE)
  expect_output(print(way), "12:00:00 to 18:00:00", fixed = TRUE)

  route <- function(...) {
    args <- list(route_id = "N", stops = line_stops[c(1, 4)], headways = line_headways,
                 speed = 20)
    given <- list(...)
    args[names(given)] <- NULL
    do.call(add_route, c(args, given))
  }
  expect_error(add_stops(data.frame()), "stop_id")
  expect_error(add_stops(list(stop_id = "n", lat = 1, lon = 2)), "data frame")
  expect_error(add_stops(data.frame(stop_id = "n", lat = 1)), "lon")
  expect_error(add_stops(data.frame(stop_id = 1, lat = 1, lon = 2)), "stop_id")
  expect_error(add_stops(data.frame(stop_id = c("n", "n"), lat = 1, lon = 2)), "once")
  expect_error(add_stops(data.frame(stop_id = "n", lat = 91, lon = 2)), "lat")
  expect_error(add_stops(data.frame(stop_id = "n", lat = 1, lon = NA_real_)), "lon")
  expect_error(route(route_id = c("N", "M")), "route_id")
  expect_error(route(stops = line_stops[1]), "at least 2")
  expect_error(route(headways = line_headways[0, ]), "headways")
  expect_error(route(headways = data.frame(start = "06:00", end = "07:00")), "headway")
  expect_error(route(headways = data.frame(start = "07:00", end = "07:00", headway = 60)),
               "before")
  expect_error(route(headways = data.frame(start = "6", end = "07:00", headway = 60)),
               "time of day")
  expect_error(route(headways = data.frame(start = "06:00", end = "07:00", headway = 0)),
               "headway")
  expect_error(route(speed = NULL), "one of the two")
  expect_error(route(times = 60), "one of the two")
  expect_error(route(speed = 0), "positive")
  expect_error(route(speed = NULL, times = c(60, 60)), "1, not 2")
  expect_error(route(speed = NULL, times = 0), "times")
  expect_error(route(mode = "BOAT"), "mode")
  expect_error(route(dwell = -1), "dwell")
  expect_error(route(direction_id = 2), "direction_id")
  expect_error(route(service_id = 3), "service_id")
  expect_error(reroute("R", "a", NULL, speed = 20), "to_stop_id")
  expect_error(reroute("R", "a", "b"), "one of the two")
  expect_error(reroute("R", "a", "b", via = "c", times = 60), "2, not 1")
  expect_error(reroute("R", "a", "b", via = 1, speed = 20), "via")
  expect_error(reroute("R", "a", "b", speed = 20, start = "09:00", end = "08:00"), "before")
})

test_that("new stops, routes and ways are in the network of the scenario", {
  local_output("data.frame")
  net <- fixture_network()
  before <- transit_patterns(net, stop_times = TRUE)
  sc <- apply_transit_scenario(net, scenario_lines())
  expect_identical(transit_patterns(net, stop_times = TRUE), before)

  s <- transit_scenario_summary(sc)
  expect_identical(s$type, c("add_stops", "add_route", "reroute"))
  expect_identical(s$route_id, c("", "N1", "2002-10"))
  expect_identical(s$stops_added, c(1L, 0L, 0L))
  expect_identical(s$patterns, c(0L, 1L, 1L))
  expect_identical(s$departures_before, c(0, 0, 58))
  expect_identical(s$departures_after, c(0, 51, 58))
  expect_true(all(is.na(s$factor)))

  t <- transit_patterns(sc, stop_times = TRUE)
  n <- nrow(before$patterns)
  expect_identical(nrow(t$patterns), n + 2L)
  expect_identical(t$patterns[seq_len(n), ], before$patterns)
  expect_identical(t$patterns$route_id[n + 1:2], c("N1", "2002-10"))
  expect_identical(t$patterns$n_stops[n + 1:2], c(3L, 21L))
  line <- t$pattern_stops[t$pattern_stops$pattern == n, ]
  expect_identical(line$stop_id, c(line_stops[1], "new:1", line_stops[4]))
  expect_identical(line$shape_dist[1], 0)
  expect_false(is.unsorted(line$shape_dist))
  # 20 km/h along the streets
  times <- t$stop_times[t$stop_times$trip_id == "N1:1", ]
  expect_identical(times$arrival, times$departure)
  expect_true(all(abs(times$arrival - line$shape_dist * 3.6 / 20) < 1.5))
  trip <- t$trips[t$trips$trip_id == "N1:1", ]
  expect_identical(trip$service_id, "peabiru:every_day")
  expect_true(trip$frequency)
  f <- t$frequencies[t$frequencies$trip_id == "N1:1", ]
  expect_identical(f$start, c(21600L, 32400L))
  expect_identical(f$end, c(32400L, 72000L))
  expect_identical(f$headway, c(600L, 1200L))
  expect_false(any(f$exact_times))
  # the trip of 2002-10 from 12:00 to 18:00, by the new stop
  way <- t$pattern_stops[t$pattern_stops$pattern == n + 1L, ]
  old <- before$pattern_stops[before$pattern_stops$pattern == 0L, ]
  expect_identical(way$stop_id, c(old$stop_id[1:3], "new:1", old$stop_id[-(1:5)]))
  inside <- t$frequencies[t$frequencies$trip_id == "2002-10-0:r1", ]
  outside <- t$frequencies[t$frequencies$trip_id == "2002-10-0", ]
  expect_identical(min(inside$start), 43200L)
  expect_lte(max(inside$end), 64800L)
  expect_false(any(outside$start >= 43200L & outside$start < 64800L))
  expect_identical(nrow(inside) + nrow(outside),
                   sum(before$frequencies$trip_id == "2002-10-0"))
  new_times <- t$stop_times[t$stop_times$trip_id == "2002-10-0:r1", ]
  old_times <- t$stop_times[t$stop_times$trip_id == "2002-10-0", ]
  expect_identical(new_times$arrival[1:3], old_times$arrival[1:3])
  leaves <- old_times$departure[3]
  expect_identical(c(new_times$arrival[4], new_times$departure[4]),
                   c(leaves + 90L, leaves + 105L))
  expect_identical(new_times$arrival[5], leaves + 225L)
  shift <- new_times$arrival[5] - old_times$arrival[6]
  expect_identical(new_times$arrival[-(1:4)] - shift, old_times$arrival[-(1:5)])

  supply <- transit_supply(sc, "2019-05-13")
  row <- supply[supply$route_id == "N1", ]
  expect_identical(c(row$trips, row$first_departure, row$last_departure),
                   c(51L, 21600L, 70800L))
  expect_lt(abs(row$speed_kmh - 20), 0.1)
  days <- check_transit_availability(sc)
  expect_true(all(days$active_services > 0))
  expect_identical(nrow(days), nrow(check_transit_availability(net)))

  # the new line is used
  points <- data.frame(id = c("a", "b"), lat = c(-23.5472, -23.5437),
                       lon = c(-46.6296, -46.6326))
  it <- suppressMessages(suppressWarnings(detailed_itineraries(
    sc, points[1, ], points[2, ], mode = c("WALK", "TRANSIT"),
    departure_datetime = as.POSIXct("2019-05-13 07:00:00", tz = "America/Sao_Paulo"),
    drop_geometry = TRUE
  )))
  expect_true("N1" %in% it$route)

  # saved, and a scenario on it
  path <- tempfile(fileext = ".network")
  on.exit(unlink(path), add = TRUE)
  save_network(sc, path)
  loaded <- load_network(path)
  expect_identical(transit_scenario_summary(loaded), s)
  expect_identical(transit_patterns(loaded, stop_times = TRUE), t)
  more <- apply_transit_scenario(sc, scale_frequency("N1", 2))
  expect_identical(utils::tail(transit_scenario_summary(more)$departures_after, 1), 102)
  back <- apply_transit_scenario(sc, add_route(
    "N2", c(line_stops[4], "new:1", line_stops[1]), line_headways[1, ], times = c(200, 300),
    dwell = 30, mode = "TRAM", direction_id = 1, service_id = "USD"
  ))
  times <- transit_patterns(back, stop_times = TRUE)$stop_times
  times <- times[times$trip_id == "N2:1", ]
  expect_identical(times$arrival, c(0L, 200L, 530L))
  expect_identical(times$departure, c(0L, 230L, 530L))
})

test_that("the new stops and the new line are drawn", {
  skip_if_not_installed("sf")
  net <- fixture_network()
  sc <- apply_transit_scenario(net, scenario_lines())
  g <- transit_network_to_sf(sc)
  expect_identical(nrow(g$stops), nrow(transit_network_to_sf(net)$stops) + 1L)
  last <- g$stops[nrow(g$stops), ]
  expect_identical(last$stop_id, "new:1")
  expect_identical(last$stop_name, "New stop")
  expect_true(last$linked_to_street)
  line <- g$routes[g$routes$route_id == "N1", ]
  expect_identical(nrow(line), 1L)
  expect_gt(nrow(sf::st_coordinates(line)), 3L)
})

test_that("stops, routes and ways that cannot be applied are errors", {
  net <- fixture_network()
  mods <- scenario_lines()
  expect_error(apply_transit_scenario(net, mods[[2]]),
               "modification 1 (add_route): the network has no stop with the stop_id 'new:1'",
               fixed = TRUE)
  expect_error(
    apply_transit_scenario(net, mods[c(1, 1)]),
    "modification 2 (add_stops): the network already has a stop with the stop_id 'new:1'",
    fixed = TRUE
  )
  expect_error(
    apply_transit_scenario(net, add_stops(data.frame(stop_id = "far", lat = 10.5, lon = -46.6))),
    "has no street that can be walked", fixed = TRUE
  )
  expect_error(
    apply_transit_scenario(net, add_route("CPTM L07", line_stops[c(1, 4)], line_headways,
                                          times = 60)),
    "already has a route with the route_id 'CPTM L07'", fixed = TRUE
  )
  overlap <- rbind(line_headways, data.frame(start = "08:00", end = "10:00", headway = 60))
  expect_error(apply_transit_scenario(net, add_route("N", line_stops[c(1, 4)], overlap,
                                                     times = 60)), "overlap")
  expect_error(
    apply_transit_scenario(net, add_route("N", line_stops[c(1, 4)], line_headways, times = 60,
                                          service_id = "nope")),
    "no service with the service_id 'nope'", fixed = TRUE
  )
  expect_error(apply_transit_scenario(net, reroute("2002-10", line_stops[3], line_stops[2],
                                                   speed = 20)),
               "no pattern of the trips selected calls at")
  expect_error(apply_transit_scenario(net, reroute("nope", line_stops[2], line_stops[3],
                                                   speed = 20)),
               "no route with the route_id 'nope'", fixed = TRUE)
})
