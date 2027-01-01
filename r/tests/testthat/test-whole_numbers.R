# The arguments that are counts or whole numbers, with the table of values
# that python/tests/test_whole_numbers.py and js/tests/whole_numbers.test.mjs
# try too: one rule in the three packages. A number as close to a whole one
# as sqrt(.Machine$double.eps) is that whole number, whichever side it is on;
# any other value is an error that names the argument.

refused <- list(2.5, 2.7, -0.4, NA, NaN, "3", TRUE, NULL)
near <- 1e-9
# Inf is no limit for these, and an error for the others
without_limit <- c("max_walk_time", "max_bike_time", "max_car_time", "n_threads", "max_options")
# NULL is the default of these
null_is_default <- c("seed", "cutoffs", "decay_value")

# What `fun` hands the engine's function `engine`, which is not run.
handed <- function(fun, engine, args) {
  stub <- function(...) {
    stop(structure(class = c("handed", "error", "condition"),
                   list(message = "handed", call = NULL, args = list(...)[-1])))
  }
  do.call(testthat::local_mocked_bindings,
          c(stats::setNames(list(stub), engine), list(.package = "peabiru")))
  tryCatch({
    suppressMessages(suppressWarnings(do.call(fun, args)))
    stop("the engine was not called")
  }, handed = function(e) e$args)
}

with_arg <- function(args, name, value) {
  args[name] <- list(value)
  args
}

test_that("whole-number arguments are rounded when near one and refused otherwise", {
  skip_if_not(utils::packageVersion("testthat") >= "3.2.0")
  net <- fixture_network()
  pts <- fixture_points()[1:3, ]
  transit <- list(net, pts, pts, mode = c("WALK", "TRANSIT"), departure_datetime = departure,
                  max_trip_duration = 30)
  limits <- c(max_walk_time = 20, max_bike_time = 20, max_car_time = 20, max_trip_duration = 29,
              max_rides = 2, max_lts = 3, n_threads = 2)
  window <- c(time_window = 5)
  draws <- c(draws_per_minute = 3, seed = 7)
  demand <- data.frame(from_id = pts$id[1], to_id = pts$id[2], trips = 1)
  cases <- list(
    list(travel_time_matrix, "rs_transit_ttm", transit, c(limits, window, draws, percentiles = 50)),
    list(expanded_travel_time_matrix, "rs_expanded", transit, c(limits, window, draws)),
    list(arrival_travel_time_matrix, "rs_expanded",
         c(transit[1:4], list(arrival_datetime = departure)), c(limits, draws)),
    list(accessibility, "rs_accessibility",
         c(transit, list(opportunities_colnames = "jobs", cutoffs = 20, decay_function = "linear",
                         decay_value = 5)),
         c(limits, window, draws, percentiles = 50, cutoffs = 20, decay_value = 10)),
    list(pareto_frontier, "rs_pareto_frontier",
         c(transit, list(fare_structure = setup_fare_structure(net, 4), fare_cutoffs = c(0, 4))),
         c(limits, window, seed = 7, percentiles = 50)),
    list(detailed_itineraries, "rs_detailed_itineraries", c(transit, drop_geometry = TRUE),
         c(limits, window, suboptimal_minutes = 0)),
    list(trip_options, "rs_trip_options", c(transit, drop_geometry = TRUE),
         c(limits, window, max_options = 3, walk_resolution = 2)),
    list(assign_demand, "rs_assign_demand", c(list(net, demand), transit[-1]), c(limits, window)),
    list(locate_facilities, "rs_locate_facilities",
         list(net, pts, pts, demand_colname = "population", cutoff = 10),
         c(n_facilities = 2, percentile = 50, max_trip_duration = 29, n_threads = 2)),
    list(floating_catchment, "rs_floating_catchment",
         list(net, pts, pts, demand_colname = "population", supply_colname = "jobs", cutoff = 10),
         c(percentile = 50, max_trip_duration = 29)),
    list(allocate_budget, "rs_allocate_budget",
         list(data.frame(group = "a", marginal = 3)), c(budget = 2)),
    list(street_edges, "rs_street_edge_attributes", list(net), c(edge_ids = 3)),
    list(transit_supply, "rs_transit_supply", list(net, "2019-05-13"), c(layover = 120)),
    list(transit_vehicles, "rs_transit_vehicles", list(net, "2019-05-13"),
         c(layover = 120, resolution = 60)),
    list(driving_directions, "rs_driving_directions",
         list(named_network(), pts, pts, departure_datetime = departure, drop_geometry = TRUE),
         c(max_car_time = 8, max_trip_duration = 9, n_threads = 2)),
    list(match_trace, "rs_match_trace", list(net, pts[c("lon", "lat")], drop_geometry = TRUE), c(n_threads = 2))
  )
  if (requireNamespace("sf", quietly = TRUE)) {
    cases <- c(cases, list(
      list(isochrone, "rs_isochrone_polygons",
           list(net, pts, mode = c("WALK", "TRANSIT"), departure_datetime = departure,
                cutoffs = 20),
           c(limits[names(limits) != "max_trip_duration"], window, draws, percentiles = 50,
             zoom = 10))
    ))
  }
  for (case in cases) {
    for (name in names(case[[4]])) {
      n <- case[[4]][[name]]
      run <- function(value) handed(case[[1]], case[[2]], with_arg(case[[3]], name, value))
      label <- paste(case[[2]], name)
      whole <- run(n)
      expect_identical(run(n - near), whole, label = paste(label, "just below"))
      expect_identical(run(n + near), whole, label = paste(label, "just above"))
      expect_identical(run(as.integer(n)), whole, label = paste(label, "as an integer"))
      values <- c(refused, if (!name %in% without_limit) list(Inf))
      for (value in values) {
        if (is.null(value) && name %in% c(null_is_default, if (case[[2]] %in% c(
          "rs_locate_facilities", "rs_floating_catchment")) "max_trip_duration",
          if (case[[2]] == "rs_isochrone_polygons") "percentiles")) next
        expect_error(run(value), name, label = paste(label, deparse(value)))
      }
    }
  }
})

test_that("a cutoff of an isochrone near a whole number of minutes is that number", {
  skip_if_not_installed("sf")
  skip_if_not(utils::packageVersion("testthat") >= "3.2.0")
  limit <- function(cutoff) {
    handed(isochrone, "rs_isochrone_polygons",
           list(fixture_network(), fixture_points()[1, ], mode = "WALK", cutoffs = cutoff,
                seed = 1))[c(6, 15)]
  }
  # 0.29 * 100 is 28.999999999999996
  expect_identical(limit(0.29 * 100), limit(29))
  expect_identical(limit(29), list(c(0, 29), 39L))
  expect_identical(limit(28.5), list(c(0, 28.5), 38L))
})

test_that("whole numbers of transit scenarios follow the same rule", {
  route <- function(times = 60, dwell = 20, headway = 600) {
    headways <- data.frame(start = "06:00", end = "09:00")
    headways$headway <- headway
    add_route("N", c("a", "b"), headways, times = times, dwell = dwell)
  }
  for (d in c(-near, near)) {
    expect_identical(route(60 + d, 20 + d, 600 + d), route())
    expect_identical(scale_frequency("x", 2, pattern = c(3 + d, 3)),
                     scale_frequency("x", 2, pattern = 3))
  }
  for (value in c(refused[1:7], list(Inf))) {
    expect_error(route(times = value), "times")
    expect_error(route(dwell = value), "dwell")
    expect_error(route(headway = value), "headway")
    expect_error(scale_frequency("x", 2, pattern = value), "pattern")
  }
})

test_that("bounds and repeats are those of the whole numbers meant", {
  check <- function(x, ...) assert_integerish(x, "x", lower = 1, upper = 99, unique = TRUE, ...)
  expect_identical(check(c(1 - near, 99 + near)), c(1L, 99L))
  expect_error(check(c(50, 50 + near)), "duplicated")
  expect_error(check(0.4), "not close to an integer")
  expect_error(check(0), "is not >= 1")
  expect_identical(assert_count(1 - near, "x", positive = TRUE), 1L)
  expect_error(assert_count(near, "x", positive = TRUE), "Must be >= 1")
  expect_identical(assign_n_threads(1 - near), 1L)
})
