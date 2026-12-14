test_that("street itineraries have their columns, types and order", {
  skip_if_not_installed("sf")
  pts <- fixture_points()
  it <- detailed_itineraries(fixture_network(), pts[1:5, ], pts[6:10, ], mode = "WALK",
                             departure_datetime = departure, n_threads = 2)
  expect_s3_class(it, "sf")
  expect_identical(names(it), c(
    "from_id", "from_lat", "from_lon", "to_id", "to_lat", "to_lon", "option",
    "departure_time", "total_duration", "total_distance", "segment", "mode",
    "segment_duration", "wait", "distance", "route", "geometry"
  ))
  expect_true(nrow(it) > 0)
  expect_type(it$option, "integer")
  expect_type(it$total_distance, "integer")
  expect_identical(unique(it$departure_time), "14:00:00")
  expect_identical(as.character(sf::st_geometry_type(it, by_geometry = FALSE)), "LINESTRING")
  expect_identical(sf::st_crs(it), sf::st_crs(4326))
  # one walking leg per pair, its distance along its line plus the walk off
  # the street at both ends
  expect_true(all(it$segment == 1L & it$mode == "WALK"))
  len <- as.numeric(sf::st_length(it))
  off <- function(p) find_snap(fixture_network(), as.data.frame(p))$distance
  off_street <- off(pts[1:5, ]) + off(pts[6:10, ])
  expect_true(all(off_street > 0))
  expect_true(all(abs(len + off_street - it$distance) <= 0.01 * it$distance + 2))

  df <- detailed_itineraries(fixture_network(), pts[1:5, ], pts[6:10, ], mode = "WALK",
                             departure_datetime = departure, drop_geometry = TRUE,
                             n_threads = 2)
  expect_identical(class(df), c("tbl_df", "tbl", "data.frame"))
  expect_identical(df, sf::st_drop_geometry(it))
})

test_that("all_to_all, single points and output_dir", {
  pts <- fixture_points()
  a <- detailed_itineraries(fixture_network(), pts[1:3, ], pts[4:5, ], mode = "CAR",
                            departure_datetime = departure, all_to_all = TRUE,
                            drop_geometry = TRUE, n_threads = 2)
  expect_identical(unique(paste(a$from_id, a$to_id)),
                   paste(rep(pts$id[1:3], each = 2), rep(pts$id[4:5], 3)))
  expect_message(
    detailed_itineraries(fixture_network(), pts[1, ], pts[4:5, ], mode = "CAR",
                         departure_datetime = departure, drop_geometry = TRUE),
    "'origins' was expanded"
  )
  expect_error(
    detailed_itineraries(fixture_network(), pts[1:3, ], pts[4:5, ], mode = "CAR",
                         departure_datetime = departure),
    "same number of rows"
  )
  dir <- tempfile()
  dir.create(dir)
  expect_identical(
    detailed_itineraries(fixture_network(), pts[1:3, ], pts[4:6, ], mode = "WALK",
                         departure_datetime = departure, drop_geometry = TRUE,
                         output_dir = dir),
    dir
  )
  files <- list.files(dir)
  expect_true(length(files) > 0)
  expect_true(all(grepl("^from_.*_to_.*\\.csv$", files)))
  # with the geometry: the WKT text last, quoted
  geo <- tempfile()
  dir.create(geo)
  detailed_itineraries(fixture_network(), pts[1:3, ], pts[4:6, ], mode = "WALK",
                       departure_datetime = departure, output_dir = geo)
  for (f in list.files(geo, full.names = TRUE)) {
    lines <- readLines(f)
    expect_match(lines[1], ",route,geometry$")
    expect_true(all(grepl(",\"LINESTRING \\(.*\\)\"$", lines[-1])))
  }
})

test_that("osm_link_ids adds the id columns", {
  skip_if_not_installed("sf")
  pts <- fixture_points()
  it <- detailed_itineraries(fixture_network(), pts[1:5, ], pts[6:10, ], mode = "CAR",
                             departure_datetime = departure, osm_link_ids = TRUE)
  expect_identical(names(it)[17:21], c("osm_id_list", "edge_id_list", "board_stop_id",
                                       "alight_stop_id", "geometry"))
  expect_true(all(grepl("^\\[([0-9]+(, [0-9]+)*)?\\]$", it$osm_id_list)))
  expect_true(all(grepl("^\\[([0-9]+(, [0-9]+)*)?\\]$", it$edge_id_list)))
  expect_true(all(it$board_stop_id == "" & it$alight_stop_id == ""))
  plain <- detailed_itineraries(fixture_network(), pts[1:5, ], pts[6:10, ], mode = "CAR",
                                departure_datetime = departure)
  expect_identical(it[, setdiff(names(it), names(it)[17:20])], plain)
})

test_that("unsupported options are errors", {
  pts <- fixture_points()
  net <- fixture_network()
  di <- function(...) detailed_itineraries(net, pts[1, ], pts[2, ], departure_datetime = departure, ...)
  expect_error(di(mode = "WALK", osm_link_ids = TRUE, drop_geometry = TRUE), "drop_geometry")
  expect_error(di(mode = "WALK", suboptimal_minutes = 5), "Must be 0")
  expect_error(di(mode = "WALK", fare_structure = list(type = "boston")), "not supported")
  # an empty data frame is not a valid new_lts
  expect_error(di(mode = "WALK", new_lts = data.frame()), "Names must include")
})

test_that("scenarios change itineraries by car", {
  pts <- fixture_points()
  net <- fixture_network()
  di <- function(...) {
    detailed_itineraries(net, pts[1:10, ], pts[11:20, ], mode = "CAR",
                         departure_datetime = departure, drop_geometry = TRUE, ...)
  }
  base <- di()
  expect_identical(di(carspeed_scale = 1), base)
  slow <- di(carspeed_scale = 0.5)
  expect_true(all(slow$total_duration >= base$total_duration))
  expect_true(any(slow$total_duration > base$total_duration))
})

test_that("ride_details adds its columns after route, NA on street legs", {
  net <- fixture_network()
  pts <- fixture_points()
  run <- function(...) {
    detailed_itineraries(net, pts[1:5, ], pts[6:10, ], mode = "WALK",
                         departure_datetime = departure, n_threads = 2, ...)
  }
  plain <- run(drop_geometry = TRUE)
  x <- run(drop_geometry = TRUE, ride_details = TRUE)
  columns <- c("trip_id", "pattern", "direction_id", "board_stop_id", "alight_stop_id",
               "board_stop_sequence", "alight_stop_sequence")
  at <- match("route", names(x))
  expect_identical(names(x)[at + 1:7], columns)
  expect_identical(x[setdiff(names(x), columns)], plain)
  expect_true(all(is.na(x[columns])))
  expect_identical(vapply(x[columns], typeof, ""),
                   c(trip_id = "character", pattern = "integer", direction_id = "integer",
                     board_stop_id = "character", alight_stop_id = "character",
                     board_stop_sequence = "integer", alight_stop_sequence = "integer"))
  expect_error(run(ride_details = "yes"), "ride_details")
  skip_if_not_installed("sf")
  both <- run(ride_details = TRUE, osm_link_ids = TRUE)
  expect_identical(names(both)[at + 1:10], c(columns, "osm_id_list", "edge_id_list", "geometry"))
})

test_that("the rides of scheduled itineraries join the tables of transit_patterns", {
  net <- poa_network()
  pts <- points_within(net, 240)
  when <- as.POSIXct("2019-05-13 14:00:00", tz = "America/Sao_Paulo")
  run <- function(...) {
    detailed_itineraries(net, pts[1:120, ], pts[121:240, ], mode = c("WALK", "TRANSIT"),
                         departure_datetime = when, max_trip_duration = 120, n_threads = 2,
                         drop_geometry = TRUE, ...)
  }
  plain <- run()
  x <- run(ride_details = TRUE)
  columns <- c("trip_id", "pattern", "direction_id", "board_stop_id", "alight_stop_id",
               "board_stop_sequence", "alight_stop_sequence")
  expect_identical(x[setdiff(names(x), columns)], plain)
  ride <- !is.na(x$pattern)
  expect_gt(sum(ride), 50)
  expect_identical(ride, x$mode != "WALK")
  expect_false(anyNA(x$trip_id[ride]))

  tables <- transit_patterns(net, stop_times = TRUE)
  rides <- as.data.frame(x[ride, ])
  rides$ride <- seq_len(nrow(rides))
  # the join of the documentation: one row per stop of each ride
  stops <- merge(rides, tables$pattern_stops, by = "pattern")
  stops <- stops[stops$stop_sequence >= stops$board_stop_sequence &
                   stops$stop_sequence <= stops$alight_stop_sequence, ]
  stops <- merge(stops, tables$stop_times, by = c("pattern", "trip_id", "stop_sequence"))
  stops <- stops[order(stops$ride, stops$stop_sequence), ]
  expect_identical(nrow(stops),
                   sum(rides$alight_stop_sequence - rides$board_stop_sequence + 1L))
  first <- stops[!duplicated(stops$ride), ]
  last <- stops[!duplicated(stops$ride, fromLast = TRUE), ]
  expect_identical(first$stop_id, rides$board_stop_id)
  expect_identical(last$stop_id, rides$alight_stop_id)
  # times never go back along a ride, and give the ride time of the leg
  expect_true(all(tapply(stops$arrival, stops$ride, function(a) all(diff(a) >= 0))))
  # (minutes with one decimal place: within 3 seconds)
  expect_true(all(abs(rides$segment_duration * 60 - (last$arrival - first$departure)) <= 3.001))
  expect_true(all(abs(rides$distance - (last$shape_dist - first$shape_dist)) <= 0.501))
  expect_identical(tables$patterns$route_id[rides$pattern + 1L], rides$route)
})
