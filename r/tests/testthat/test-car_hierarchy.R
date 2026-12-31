# build_network(car_hierarchy = TRUE). That the trips by the hierarchy take
# the seconds of the search is tested in the core on thousands of networks;
# these check the R layer.

# The sample network with street names and with its car trips prepared.
prepared_network <- local({
  network <- NULL
  function() {
    if (is.null(network)) {
      network <<- build_network(fixture_path(), n_threads = 2, street_names = TRUE,
                                car_hierarchy = TRUE)
    }
    network
  }
})

# The seconds of each pair, from the maneuvers.
seconds_of <- function(x) {
  tapply(x$duration, paste(x$from_id, x$to_id), sum)
}

test_that("car trips take the same time by the hierarchy", {
  local_output("data.frame")
  net <- prepared_network()
  named <- named_network()
  pts <- fixture_points()
  directions <- function(n, ...) {
    driving_directions(n, pts, pts, all_to_all = TRUE, drop_geometry = TRUE,
                       n_threads = 2, ...)
  }
  want <- seconds_of(directions(named))
  expect_gt(length(want), 600)
  expect_identical(seconds_of(directions(net)), want)
  # the trips within a limit are the same ones
  short <- seconds_of(directions(named, max_trip_duration = 5))
  expect_lt(length(short), length(want))
  expect_identical(seconds_of(directions(net, max_trip_duration = 5)), short)

  trips <- function(n, ...) {
    x <- detailed_itineraries(n, pts, pts, all_to_all = TRUE, mode = "CAR",
                              departure_datetime = departure, drop_geometry = TRUE,
                              n_threads = 2, ...)
    x[, setdiff(names(x), c("distance", "total_distance"))]
  }
  expect_gt(nrow(trips(named)), 600)
  expect_equal(trips(net), trips(named))

  # a call that changes the speeds of cars searches, on both
  expect_identical(directions(net, carspeed_scale = 0.5),
                   directions(named, carspeed_scale = 0.5))
  # and so do the matrices
  matrix_of <- function(n) travel_time_matrix(n, pts, pts, mode = "CAR", n_threads = 2)
  expect_identical(matrix_of(net), matrix_of(named))
})

test_that("a network says that it has the car hierarchy", {
  net <- prepared_network()
  expect_true(rs_network_info(net$ptr)$car_hierarchy)
  expect_false(rs_network_info(named_network()$ptr)$car_hierarchy)
  expect_output(print(net), "edges, with street names and the car hierarchy\n")
  only <- build_network(fixture_path(), n_threads = 2, car_hierarchy = TRUE)
  expect_output(print(only), "edges, with the car hierarchy\n")
  expect_no_match(capture.output(print(named_network())), "hierarchy")
  expect_error(build_network(fixture_path(), car_hierarchy = NA), "car_hierarchy")
  expect_error(build_network(fixture_path(), car_hierarchy = "yes"), "car_hierarchy")
})

test_that("the car hierarchy is saved with the network", {
  local_output("data.frame")
  net <- prepared_network()
  pts <- fixture_points()
  path <- tempfile(fileext = ".network")
  on.exit(unlink(path), add = TRUE)
  save_network(net, path)
  expect_identical(readBin(path, "raw", 9)[9], as.raw(3))
  loaded <- load_network(path)
  expect_identical(capture.output(print(loaded)), capture.output(print(net)))
  directions <- function(n) {
    driving_directions(n, pts, pts, all_to_all = TRUE, drop_geometry = TRUE, n_threads = 2)
  }
  expect_identical(directions(loaded), directions(net))
})

test_that("the cache of a network tells the car hierarchy apart", {
  dir <- tempfile("peabiru-hierarchy-")
  dir.create(dir)
  on.exit(unlink(dir, recursive = TRUE), add = TRUE)
  file.copy(file.path(fixture_path(), c("spo_osm.pbf", "spo_gtfs.zip")), dir)
  said <- function(...) {
    msgs <- character()
    net <- withCallingHandlers(
      build_network(dir, n_threads = 2, verbose = TRUE, cache = TRUE, ...),
      message = function(m) {
        msgs <<- c(msgs, conditionMessage(m))
        invokeRestart("muffleMessage")
      }
    )
    list(text = paste(msgs, collapse = ""), has = rs_network_info(net$ptr)$car_hierarchy)
  }
  expect_match(said()$text, "there is no cache yet")
  on <- said(car_hierarchy = TRUE)
  expect_match(on$text, "built with other options \\(now car_hierarchy=true\\)")
  expect_true(on$has)
  on <- said(car_hierarchy = TRUE)
  expect_match(on$text, "from the cache")
  expect_true(on$has)
  off <- said()
  expect_match(off$text, "built with other options")
  expect_false(off$has)
})

test_that("a public transport scenario keeps the car hierarchy, unless it adds stops", {
  net <- prepared_network()
  fewer <- apply_transit_scenario(net, scale_frequency("CPTM L07", 2))
  expect_true(rs_network_info(fewer$ptr)$car_hierarchy)
  stops <- add_stops(data.frame(stop_id = "new", lon = -46.6335, lat = -23.5505))
  expect_false(rs_network_info(apply_transit_scenario(net, stops)$ptr)$car_hierarchy)
})
