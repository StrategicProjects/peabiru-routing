# save_network(mappable = TRUE), the file load_network() uses where it is,
# and verify_network(). That every function gives the same on it is tested
# in the core; these check the R layer.

# The sample network with street names and the car hierarchy, and a file of
# it, mappable or not.
full_network <- local({
  network <- NULL
  function() {
    if (is.null(network)) {
      network <<- build_network(fixture_path(), n_threads = 2, street_names = TRUE,
                                car_hierarchy = TRUE)
    }
    network
  }
})

network_file_of <- function(mappable, env = parent.frame()) {
  path <- tempfile(fileext = ".network")
  do.call(on.exit, list(bquote(unlink(.(path))), add = TRUE), envir = env)
  out <- withVisible(save_network(full_network(), path, mappable = mappable))
  expect_identical(out, list(value = path, visible = FALSE))
  path
}

bytes_of <- function(path) readBin(path, "raw", file.size(path))

# What a network gives: directions, itineraries, matrices and a match.
tables_of <- function(network) {
  pts <- fixture_points()
  few <- pts[1:8, ]
  matrix_of <- function(mode) {
    travel_time_matrix(network, pts, pts, mode = mode, n_threads = 2)
  }
  list(
    directions = driving_directions(network, few, few, all_to_all = TRUE,
                                    drop_geometry = TRUE, n_threads = 2),
    osrm = driving_directions(network, few[1:3, ], few[6:8, ], format = "osrm",
                              n_threads = 2),
    car = detailed_itineraries(network, few, few, all_to_all = TRUE, mode = "CAR",
                               departure_datetime = departure, drop_geometry = TRUE,
                               n_threads = 2),
    match = match_trace(network, few, radius = 1000, drop_geometry = TRUE, n_threads = 2),
    snap = find_snap(network, pts),
    streets = street_edges(network, seq(0, 200, 7)),
    walk = matrix_of("WALK"),
    bicycle = matrix_of("BICYCLE"),
    drive = matrix_of("CAR"),
    transit = travel_time_matrix(
      network, pts, pts, mode = c("WALK", "TRANSIT"),
      departure_datetime = departure,
      time_window = 5, draws_per_minute = 1, seed = 7, n_threads = 2
    )
  )
}

test_that("a network used from its file gives the same tables", {
  local_output("data.frame")
  whole <- network_file_of(FALSE)
  mappable <- network_file_of(TRUE)
  expect_identical(bytes_of(whole)[9], as.raw(3))
  expect_identical(bytes_of(mappable)[9], as.raw(4))
  loaded <- load_network(whole)
  mapped <- load_network(mappable)
  expect_identical(rs_network_info(mapped$ptr), rs_network_info(loaded$ptr))
  expect_identical(capture.output(print(mapped)), capture.output(print(full_network())))
  expect_output(print(mapped), "with street names and the car hierarchy")
  expect_identical(mapped$data_path, full_network()$data_path)
  want <- tables_of(loaded)
  for (x in want) expect_gt(NROW(x), 0)
  expect_identical(tables_of(mapped), want)
  # saved again, either way, the same files
  again <- tempfile(fileext = ".network")
  on.exit(unlink(again), add = TRUE)
  save_network(mapped, again)
  expect_identical(bytes_of(again), bytes_of(whole))
  save_network(mapped, again, mappable = TRUE)
  expect_identical(bytes_of(again), bytes_of(mappable))
})

test_that("a network is saved over the file it uses", {
  local_output("data.frame")
  path <- network_file_of(TRUE)
  bytes <- bytes_of(path)
  mapped <- load_network(path)
  want <- tables_of(full_network())
  save_network(mapped, path, mappable = TRUE)
  expect_identical(bytes_of(path), bytes)
  expect_identical(tables_of(mapped), want)
  # and in the other format, which is another file under the same name
  save_network(mapped, path)
  expect_identical(bytes_of(path)[9], as.raw(3))
  expect_identical(tables_of(mapped), want)
  expect_identical(tables_of(load_network(path)), want)
})

test_that("a scenario outlives the network it was made from", {
  local_output("data.frame")
  path <- network_file_of(TRUE)
  bytes <- bytes_of(path)
  mapped <- load_network(path)
  stops <- add_stops(data.frame(stop_id = "new", lon = -46.6335, lat = -23.5505))
  more <- apply_transit_scenario(mapped, stops)
  walk <- function() {
    travel_time_matrix(more, fixture_points(), fixture_points(), mode = "WALK", n_threads = 2)
  }
  want <- walk()
  rm(mapped)
  gc()
  expect_identical(walk(), want)
  # never written to
  expect_identical(bytes_of(path), bytes)
})

test_that("verify_network() finds what is wrong with a file", {
  other <- tempfile(fileext = ".network")
  on.exit(unlink(other))
  save_network(fixture_network(), other)
  expect_identical(withVisible(verify_network(other)), list(value = NULL, visible = FALSE))
  for (mappable in c(FALSE, TRUE)) {
    path <- network_file_of(mappable)
    expect_null(verify_network(path))
    bytes <- bytes_of(path)
    for (at in c(201, length(bytes) %/% 3, length(bytes) - 100)) {
      flipped <- bytes
      flipped[at] <- xor(flipped[at], as.raw(0x10))
      writeBin(flipped, other)
      expect_error(verify_network(other), "the saved network is (damaged|not consistent)")
      expect_error(verify_network(other), basename(other), fixed = TRUE)
    }
    writeBin(bytes[seq_len(length(bytes) %/% 2)], other)
    expect_error(verify_network(other), "the saved network is incomplete")
    expect_error(load_network(other), "the saved network is incomplete")
  }
  # what load_network() does not look at: a latitude
  bytes[201] <- xor(bytes[201], as.raw(1))
  writeBin(bytes, other)
  # (on Windows files are not mapped: the file is read whole and checked)
  if (.Platform$OS.type == "windows") {
    expect_error(load_network(other), "damaged")
  } else {
    expect_s3_class(load_network(other), "peabiru_network")
  }
  expect_error(verify_network(other), "damaged")

  writeLines("stop_id,stop_name", other)
  expect_error(verify_network(other), "not a saved peabiru network")
  expect_error(verify_network(tempfile()), "does not exist")
  expect_error(verify_network(tempdir()), "does not exist")
  expect_error(verify_network(1), "path")
})

test_that("save_network() checks mappable", {
  path <- tempfile()
  for (value in list(NA, "yes", c(TRUE, FALSE), NULL)) {
    expect_error(save_network(fixture_network(), path, mappable = value), "mappable")
  }
  expect_false(file.exists(path))
})
