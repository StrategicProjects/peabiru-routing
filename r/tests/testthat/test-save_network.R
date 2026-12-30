saved_fixture <- function(env = parent.frame()) {
  path <- tempfile(fileext = ".network")
  do.call(on.exit, list(bquote(unlink(.(path))), add = TRUE), envir = env)
  save_network(fixture_network(), path)
  path
}

test_that("a saved network is read back with the same fields", {
  network <- fixture_network()
  path <- tempfile(fileext = ".network")
  on.exit(unlink(path))
  expect_false(file.exists(path))
  out <- withVisible(save_network(network, path))
  expect_false(out$visible)
  expect_identical(out$value, path)
  expect_gt(file.size(path), 1e5)

  loaded <- load_network(path)
  expect_s3_class(loaded, "peabiru_network")
  expect_identical(loaded$data_path, network$data_path)
  expect_identical(loaded$elevation, network$elevation)
  expect_identical(loaded$has_tif, network$has_tif)
  expect_identical(capture.output(print(loaded)), capture.output(print(network)))
  expect_identical(check_transit_availability(loaded, dates = "2019-05-13"),
                   check_transit_availability(network, dates = "2019-05-13"))
})

test_that("a network read back routes as the one that was saved", {
  local_output("data.frame")
  network <- fixture_network()
  loaded <- load_network(saved_fixture())
  pts <- fixture_points()
  when <- as.POSIXct("2019-05-13 14:00:00", tz = "America/Sao_Paulo")
  for (mode in c("WALK", "BICYCLE", "CAR")) {
    expect_identical(
      travel_time_matrix(loaded, pts, pts, mode = mode, n_threads = 2),
      travel_time_matrix(network, pts, pts, mode = mode, n_threads = 2)
    )
  }
  transit <- function(net) {
    travel_time_matrix(net, pts, pts, mode = c("WALK", "TRANSIT"),
                       departure_datetime = when, time_window = 20,
                       percentiles = c(25, 50, 75), draws_per_minute = 2,
                       seed = 7, n_threads = 2)
  }
  expect_identical(transit(loaded), transit(network))
  expanded <- function(net) {
    expanded_travel_time_matrix(net, pts[1:20, ], pts, mode = c("WALK", "TRANSIT"),
                                departure_datetime = when, time_window = 5,
                                breakdown = TRUE, draws_per_minute = 1,
                                seed = 7, n_threads = 2)
  }
  expect_identical(expanded(loaded), expanded(network))
  expect_identical(find_snap(loaded, pts), find_snap(network, pts))
  # without sf the box is asked for as numbers
  expect_identical(street_network_bbox(loaded, output = "vector"),
                   street_network_bbox(network, output = "vector"))
})

test_that("saving twice, and saving what was read, give the same file", {
  first <- saved_fixture()
  second <- saved_fixture()
  bytes <- readBin(first, "raw", file.size(first))
  expect_identical(readBin(second, "raw", file.size(second)), bytes)
  third <- tempfile(fileext = ".network")
  on.exit(unlink(third))
  save_network(load_network(first), third)
  expect_identical(readBin(third, "raw", file.size(third)), bytes)
})

test_that("an elevation model and its raster survive the file", {
  dir <- tempfile("elev")
  dir.create(dir)
  path <- tempfile(fileext = ".network")
  on.exit(unlink(c(dir, path), recursive = TRUE))
  file.copy(file.path(fixture_path(), c("spo_osm.pbf", "spo_gtfs.zip")), dir)
  file.copy(test_path("fixtures", "spo_hills.tif"), dir)
  network <- build_network(dir, elevation = "MINETTI", n_threads = 2)
  save_network(network, path)
  loaded <- load_network(path)
  expect_identical(loaded$elevation, "MINETTI")
  expect_true(loaded$has_tif)
  local_output("data.frame")
  pts <- fixture_points()
  expect_identical(
    travel_time_matrix(loaded, pts, pts, mode = "WALK", n_threads = 2),
    travel_time_matrix(network, pts, pts, mode = "WALK", n_threads = 2)
  )
})

test_that("files that are not a saved network are refused", {
  path <- saved_fixture()
  bytes <- readBin(path, "raw", file.size(path))
  other <- tempfile(fileext = ".network")
  on.exit(unlink(other))

  # cut short
  writeBin(bytes[seq_len(length(bytes) %/% 2)], other)
  expect_error(load_network(other), "incomplete")
  # one byte changed
  damaged <- bytes
  at <- length(bytes) %/% 3
  damaged[at] <- xor(damaged[at], as.raw(0x10))
  writeBin(damaged, other)
  expect_error(load_network(other), "damaged")
  # another version of the format
  newer <- bytes
  newer[9] <- as.raw(3)
  writeBin(newer, other)
  expect_error(load_network(other), "saved in format 3 by peabiru .* reads formats 1 and 2 only: build the network again")
  # something else altogether
  writeLines("stop_id,stop_name", other)
  expect_error(load_network(other), "not a saved peabiru network")
  expect_error(load_network(fixture_path()), "does not exist")
  expect_error(load_network(tempfile()), "does not exist")
  expect_error(load_network(1), "path")
})

test_that("save_network() checks its arguments", {
  network <- fixture_network()
  expect_error(save_network("network", tempfile()), "network")
  expect_error(save_network(network, NA_character_), "path")
  expect_error(save_network(network, c("a", "b")), "path")
  expect_error(save_network(network, tempdir()), "is a directory")
  expect_error(save_network(network, file.path(tempfile("nowhere"), "x.network")),
               "x.network")
  reloaded <- unserialize(serialize(network, NULL))
  expect_error(save_network(reloaded, tempfile()), "save_network\\(\\)")
})
