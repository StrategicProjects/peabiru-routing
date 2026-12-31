# build_network(car_only = TRUE): car trips as on the whole network, and an
# error for everything else.

# The sample data without its GTFS feed.
streets_path <- local({
  path <- NULL
  function() {
    if (is.null(path)) {
      path <<- tempfile("peabiru-streets-")
      dir.create(path)
      file.copy(file.path(fixture_path(), "spo_osm.pbf"), path)
    }
    path
  }
})

streets_network <- local({
  networks <- list()
  function(car_only) {
    key <- as.character(car_only)
    if (is.null(networks[[key]])) {
      networks[[key]] <<- build_network(streets_path(), n_threads = 2, street_names = TRUE,
                                        car_hierarchy = TRUE, car_only = car_only)
    }
    networks[[key]]
  }
})

test_that("car trips are those of the whole network", {
  local_output("data.frame")
  every <- streets_network(FALSE)
  cars <- streets_network(TRUE)
  pts <- fixture_points()
  path <- tempfile(fileext = ".network")
  on.exit(unlink(path), add = TRUE)
  save_network(cars, path, mappable = TRUE)
  tables <- function(network) {
    list(
      driving_directions(network, pts, pts, all_to_all = TRUE, drop_geometry = TRUE,
                         n_threads = 2),
      travel_time_matrix(network, pts, pts, mode = "CAR", n_threads = 2),
      find_snap(network, pts, mode = "CAR")
    )
  }
  want <- tables(every)
  expect_gt(nrow(want[[1]]), 600)
  for (network in list(cars, load_network(path))) {
    expect_lt(rs_network_info(network$ptr)$edges, rs_network_info(every$ptr)$edges)
    expect_identical(tables(network), want)
  }
})

test_that("a network says that it is for cars alone", {
  cars <- streets_network(TRUE)
  expect_true(rs_network_info(cars$ptr)$car_only)
  expect_output(print(cars), "edges, for cars alone, with street names and the car hierarchy\n")
  expect_output(print(cars), "transit:   none (built for cars alone)", fixed = TRUE)
  expect_no_match(capture.output(print(streets_network(FALSE))), "cars alone")
  path <- tempfile(fileext = ".network")
  on.exit(unlink(path), add = TRUE)
  for (mappable in c(FALSE, TRUE)) {
    save_network(cars, path, mappable = mappable)
    expect_null(verify_network(path))
    loaded <- load_network(path)
    expect_identical(capture.output(print(loaded)), capture.output(print(cars)))
  }
})

test_that("other modes are an error on a network for cars alone", {
  cars <- streets_network(TRUE)
  few <- fixture_points()[1:3, ]
  when <- departure
  calls <- list(
    function(mode) travel_time_matrix(cars, few, few, mode = mode, departure_datetime = when),
    function(mode) {
      accessibility(cars, few, few, opportunities_colnames = "schools", mode = mode,
                    cutoffs = 30, departure_datetime = when)
    },
    function(mode) {
      detailed_itineraries(cars, few, few, mode = mode, drop_geometry = TRUE,
                           departure_datetime = when)
    },
    function(mode) {
      trip_options(cars, few, few, mode = mode, drop_geometry = TRUE, departure_datetime = when)
    }
  )
  if (requireNamespace("sf", quietly = TRUE)) {
    for (polygons in c(TRUE, FALSE)) local({
      areas <- polygons
      calls[[length(calls) + 1]] <<- function(mode) {
        isochrone(cars, few, mode = mode, cutoffs = 10, polygon_output = areas,
                  departure_datetime = when)
      }
    })
  }
  for (call in calls) {
    for (mode in c("WALK", "BICYCLE")) {
      expect_error(call(mode),
                   paste0("no streets for ", mode, ": it was built for cars alone"))
    }
    expect_error(call(c("WALK", "TRANSIT")), "no public transport: it was built for cars alone")
    expect_error(call(c("CAR", "TRANSIT")), "no public transport: it was built for cars alone")
  }
  expect_error(find_snap(cars, few, mode = "WALK"), "no streets for WALK")
  expect_error(expanded_travel_time_matrix(cars, few, few, mode = c("WALK", "TRANSIT"),
                                           departure_datetime = when),
               "no public transport: it was built for cars alone")
  expect_error(arrival_travel_time_matrix(cars, few, few, mode = c("WALK", "TRANSIT"),
                                          arrival_datetime = when),
               "no public transport: it was built for cars alone")
  expect_error(apply_transit_scenario(cars, scale_frequency("CPTM L07", 2)),
               "no public transport: it was built for cars alone")
})

test_that("building a network for cars alone checks the data and the argument", {
  expect_error(build_network(fixture_path(), n_threads = 2, car_only = TRUE),
               "spo_gtfs.zip: a network for cars alone \\(car_only\\) has no public transport")
  expect_error(build_network(streets_path(), car_only = NA), "car_only")
  expect_error(build_network(streets_path(), car_only = "yes"), "car_only")
})

test_that("the cache tells a network for cars alone apart", {
  dir <- tempfile("peabiru-cars-")
  dir.create(dir)
  on.exit(unlink(dir, recursive = TRUE), add = TRUE)
  file.copy(file.path(fixture_path(), "spo_osm.pbf"), dir)
  said <- function(...) {
    msgs <- character()
    net <- withCallingHandlers(
      build_network(dir, n_threads = 2, verbose = TRUE, cache = TRUE, ...),
      message = function(m) {
        msgs <<- c(msgs, conditionMessage(m))
        invokeRestart("muffleMessage")
      }
    )
    list(text = paste(msgs, collapse = ""), only = rs_network_info(net$ptr)$car_only)
  }
  expect_match(said()$text, "there is no cache yet")
  on <- said(car_only = TRUE)
  expect_match(on$text, "built with other options \\(now car_only=true\\)")
  expect_true(on$only)
  # in a format that is read whole
  expect_identical(readBin(file.path(dir, "peabiru.network"), "raw", 9)[9], as.raw(3))
  on <- said(car_only = TRUE)
  expect_match(on$text, "from the cache")
  expect_true(on$only)
  off <- said()
  expect_match(off$text, "built with other options")
  expect_false(off$only)
})
