# detailed_itineraries() by public transport on the fixture, whose GTFS is
# frequency-based: routed with expected waits (the search of trip_options()).

transit_itineraries <- function(..., n_threads = 2, quiet = TRUE) {
  pts <- fixture_points()
  call <- function() {
    detailed_itineraries(fixture_network(), pts[1:12, ], pts[13:24, ],
                         mode = c("WALK", "TRANSIT"), departure_datetime = departure,
                         drop_geometry = TRUE, n_threads = n_threads, ...)
  }
  if (quiet) suppressMessages(call()) else call()
}

test_that("frequency-based networks are routed with expected waits, and say so", {
  local_output("data.frame")
  expect_message(it <- transit_itineraries(quiet = FALSE), class = "peabiru_expected_wait")
  # one message per call
  n <- 0
  withCallingHandlers(transit_itineraries(quiet = FALSE),
                      peabiru_expected_wait = function(m) {
                        n <<- n + 1
                        invokeRestart("muffleMessage")
                      })
  expect_identical(n, 1)
  expect_message(transit_itineraries(quiet = FALSE), "frequency-based trips")
  # the column, after wait
  at <- match("wait", names(it))
  expect_identical(names(it)[at + 1:3], c("expected_wait", "distance", "route"))
  expect_type(it$expected_wait, "logical")
  expect_false(anyNA(it$expected_wait))
  ride <- it$route != ""
  expect_gt(sum(ride), 5)
  # every route of the fixture runs by frequency without exact_times
  expect_identical(it$expected_wait, ride)
  expect_true(all(it$wait[!ride] == 0))
  # a minute to board and half a headway (a minute, at least)
  expect_true(all(it$wait[ride] >= 1.5))
  # the legs and waits add up to the total (each rounded to a tenth)
  key <- paste(it$from_id, it$to_id, it$option)
  sums <- tapply(it$segment_duration + it$wait, key, sum)
  total <- tapply(it$total_duration, key, function(x) x[1])
  legs <- tapply(it$segment, key, length)
  expect_true(all(abs(sums - total) <= 0.05 * 2 * legs + 1e-9))
  # one option per pair, and the same on every call
  expect_true(all(it$option == 1L))
  expect_identical(transit_itineraries(), it)
  expect_identical(transit_itineraries(n_threads = 1), it)
})

test_that("the itinerary is the fastest option of trip_options() on total time", {
  local_output("data.frame")
  pts <- fixture_points()
  it <- transit_itineraries(ride_details = TRUE)
  opt <- trip_options(fixture_network(), pts[1:12, ], pts[13:24, ],
                      mode = c("WALK", "TRANSIT"), departure_datetime = departure,
                      criteria = "TIME", drop_geometry = TRUE, ride_details = TRUE,
                      n_threads = 2)
  best <- opt$itineraries[opt$itineraries$option == 1L, ]
  expect_identical(nrow(best), nrow(it))
  shared <- intersect(names(it), names(best))
  expect_true(all(c("from_id", "to_id", "segment", "mode", "segment_duration", "wait",
                    "distance", "route", "trip_id", "pattern", "board_stop_id",
                    "alight_stop_id") %in% shared))
  rownames(best) <- NULL
  expect_identical(it[shared], best[shared])
  first <- opt$options[opt$options$option == 1L, ]
  one <- it[it$segment == 1L, ]
  expect_identical(one$total_duration, first$total_time)
  # a ride names the trip of frequencies.txt that gives its times
  expect_false(anyNA(it$trip_id[it$expected_wait]))
})

test_that("alternatives, fares and limits on a frequency-based network", {
  local_output("data.frame")
  it <- transit_itineraries()
  alt <- transit_itineraries(shortest_path = FALSE)
  # the fastest alternative of each pair is the itinerary of shortest_path
  key <- function(x) paste(x$from_id, x$to_id)
  expect_identical(tapply(alt$total_duration, key(alt), min),
                   tapply(it$total_duration, key(it), min))
  expect_gte(nrow(unique(alt[c("from_id", "to_id", "option")])),
             nrow(unique(it[c("from_id", "to_id", "option")])))
  # slower alternatives are not kept there
  expect_error(transit_itineraries(shortest_path = FALSE, suboptimal_minutes = 5L),
               "Must be 0 on a network with frequency-based trips")
  # 200 departure minutes are no problem to a search that draws nothing
  expect_no_error(detailed_itineraries(
    fixture_network(), fixture_points()[1, ], fixture_points()[20, ],
    mode = c("WALK", "TRANSIT"), departure_datetime = departure, time_window = 200L,
    shortest_path = FALSE, max_trip_duration = 30L, drop_geometry = TRUE
  ) |> suppressMessages())
  # fares
  fares <- setup_fare_structure(fixture_network(), base_fare = 4.4, by = "MODE")
  fared <- transit_itineraries(fare_structure = fares)
  expect_true(all(c("total_fare", "cumulative_fare", "expected_wait") %in% names(fared)))
  expect_identical(fared$total_duration, it$total_duration)
  rides <- tapply(fared$route != "", key(fared), sum)
  paid <- tapply(fared$total_fare, key(fared), max)
  expect_identical(unname(paid > 0), unname(rides > 0))
  # one ride at most
  one <- transit_itineraries(max_rides = 1L)
  expect_true(all(tapply(one$route != "", key(one), sum) <= 1))
})

test_that("street itineraries on the same network have no such column or message", {
  local_output("data.frame")
  pts <- fixture_points()
  expect_no_message(
    it <- detailed_itineraries(fixture_network(), pts[1:3, ], pts[4:6, ], mode = "WALK",
                               departure_datetime = departure, drop_geometry = TRUE),
    class = "peabiru_expected_wait"
  )
  expect_false("expected_wait" %in% names(it))
})

test_that("the files of output_dir have the column", {
  pts <- fixture_points()
  dir <- tempfile()
  dir.create(dir)
  expect_message(
    detailed_itineraries(fixture_network(), pts[1:4, ], pts[21:24, ],
                         mode = c("WALK", "TRANSIT"), departure_datetime = departure,
                         drop_geometry = TRUE, output_dir = dir),
    class = "peabiru_expected_wait"
  )
  local_output("data.frame")
  it <- suppressMessages(detailed_itineraries(
    fixture_network(), pts[1:4, ], pts[21:24, ], mode = c("WALK", "TRANSIT"),
    departure_datetime = departure, drop_geometry = TRUE
  ))
  files <- list.files(dir, full.names = TRUE)
  expect_gt(length(files), 0)
  rows <- do.call(rbind, lapply(files, read.csv, colClasses = c(from_id = "character",
                                                               to_id = "character")))
  at <- match("wait", names(rows))
  expect_identical(names(rows)[at + 1], "expected_wait")
  # written as true and false
  expect_true(all(grepl(",(true|false),", readLines(files[1])[-1])))
  rows$expected_wait <- rows$expected_wait %in% c(TRUE, "true")
  rows <- rows[order(match(paste(rows$from_id, rows$to_id), paste(it$from_id, it$to_id))), ]
  expect_identical(rows$expected_wait, it$expected_wait)
  expect_equal(rows$wait, it$wait)
})
