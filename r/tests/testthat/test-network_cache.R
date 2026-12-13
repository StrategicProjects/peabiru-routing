# build_network(cache = TRUE): the network kept in data_path and read back.

# A copy of the sample data in a temporary directory, removed when the
# calling test ends (the installed sample is never written to).
cache_dir <- function(env = parent.frame()) {
  dir <- tempfile("peabiru-cache-")
  dir.create(dir)
  do.call(on.exit, list(bquote(unlink(.(dir), recursive = TRUE)), add = TRUE),
          envir = env)
  file.copy(file.path(fixture_path(), c("spo_osm.pbf", "spo_gtfs.zip", "spo_points.csv")),
            dir)
  dir
}

# The messages of build_network(dir, verbose = TRUE, ...), and the network.
build_noted <- function(dir, ...) {
  msgs <- character()
  network <- withCallingHandlers(
    build_network(dir, n_threads = 2, verbose = TRUE, ...),
    message = function(m) {
      msgs <<- c(msgs, conditionMessage(m))
      invokeRestart("muffleMessage")
    }
  )
  list(network = network, messages = paste(msgs, collapse = ""))
}

touch <- function(path, secs) {
  Sys.setFileTime(path, file.mtime(path) + secs)
}

test_that("the cache is made, then used, and gives the same results", {
  local_output("data.frame")
  dir <- cache_dir()
  file <- file.path(dir, "peabiru.network")
  first <- build_noted(dir, cache = TRUE)
  expect_match(first$messages, "Not using the cache .*there is no cache yet")
  expect_match(first$messages, "Kept in the cache")
  expect_true(file.exists(file))
  # nothing else is left there
  expect_setequal(list.files(dir, all.files = TRUE, no.. = TRUE),
                  c("peabiru.network", "spo_gtfs.zip", "spo_osm.pbf", "spo_points.csv"))

  second <- build_noted(dir, cache = TRUE)
  expect_match(second$messages, "from the cache")
  expect_no_match(second$messages, "Finished building")
  expect_identical(second$network$data_path, first$network$data_path)
  expect_identical(second$network$has_tif, FALSE)
  expect_identical(second$network$elevation, "NONE")

  plain <- build_network(dir, n_threads = 2)
  pts <- fixture_points()
  outputs <- function(net) {
    list(
      travel_time_matrix(net, pts, pts, mode = c("WALK", "TRANSIT"),
                         departure_datetime = departure, time_window = 20,
                         percentiles = c(25, 50, 75), draws_per_minute = 2,
                         seed = 7, n_threads = 2),
      detailed_itineraries(net, pts[1:5, ], pts[6:10, ], mode = c("WALK", "TRANSIT"),
                           departure_datetime = departure, n_threads = 2,
                           drop_geometry = TRUE),
      transit_patterns(net)
    )
  }
  quiet <- function(net) suppressMessages(suppressWarnings(outputs(net)))
  expected <- quiet(plain)
  expect_identical(quiet(second$network), expected)
  expect_identical(quiet(first$network), expected)

  # overwrite = TRUE builds and replaces a valid cache
  again <- build_noted(dir, cache = TRUE, overwrite = TRUE)
  expect_match(again$messages, "a rebuild was asked for")
  expect_match(build_noted(dir, cache = TRUE)$messages, "from the cache")
})

test_that("a changed input or option builds again", {
  dir <- cache_dir()
  reason <- function(...) build_noted(dir, cache = TRUE, ...)$messages
  expect_match(reason(), "there is no cache yet")
  expect_match(reason(), "from the cache")

  touch(file.path(dir, "spo_osm.pbf"), 10)
  expect_match(reason(), "the file spo_osm.pbf changed")
  touch(file.path(dir, "spo_gtfs.zip"), 10)
  expect_match(reason(), "the file spo_gtfs.zip changed")
  expect_match(reason(), "from the cache")

  file.copy(file.path(dir, "spo_gtfs.zip"), file.path(dir, "other.zip"))
  expect_match(reason(), "the file other.zip is new")
  unlink(file.path(dir, "other.zip"))
  expect_match(reason(), "the file other.zip is gone")

  # a file that has "tif" in its name turns off the swap of origins and
  # destinations, so the network is built again with it noted
  writeLines("x", file.path(dir, "notes_tif.txt"))
  expect_match(reason(), "built with other options")
  expect_true(build_network(dir, n_threads = 2, cache = TRUE)$has_tif)
  unlink(file.path(dir, "notes_tif.txt"))
  expect_match(reason(), "built with other options")
  expect_match(reason(), "from the cache")
})

test_that("a cut short or damaged cache is built again, never an error", {
  dir <- cache_dir()
  file <- file.path(dir, "peabiru.network")
  build_network(dir, n_threads = 2, cache = TRUE)
  bytes <- readBin(file, "raw", file.size(file))
  writeBin(bytes[seq_len(length(bytes) %/% 2)], file)
  res <- build_noted(dir, cache = TRUE)
  expect_match(res$messages, "the cache could not be read")
  expect_identical(readBin(file, "raw", file.size(file)), bytes)
  writeBin(charToRaw("not a network"), file)
  expect_match(build_noted(dir, cache = TRUE)$messages, "not a saved network")
  expect_match(build_noted(dir, cache = TRUE)$messages, "from the cache")
})

test_that("a directory that cannot be written builds, with one warning", {
  skip_on_os("windows")
  dir <- cache_dir()
  Sys.chmod(dir, "0555")
  on.exit(Sys.chmod(dir, "0755"), add = TRUE, after = FALSE)
  # root writes anyway
  skip_if(file.create(file.path(dir, "probe"), showWarnings = FALSE))
  expect_warning(
    network <- build_network(dir, n_threads = 2, cache = TRUE),
    class = "peabiru_cache_not_saved"
  )
  expect_s3_class(network, "peabiru_network")
  expect_false(file.exists(file.path(dir, "peabiru.network")))
})

test_that("cache = FALSE neither reads nor writes the cache", {
  dir <- cache_dir()
  file <- file.path(dir, "peabiru.network")
  build_network(dir, n_threads = 2)
  expect_false(file.exists(file))
  # a cache that is there is not read: a file that is not one is no error
  writeBin(charToRaw("not a network"), file)
  res <- build_noted(dir)
  expect_match(res$messages, "Finished building")
  expect_no_match(res$messages, "the cache")
  expect_identical(readBin(file, "raw", 100), charToRaw("not a network"))
  expect_error(build_network(dir, cache = NA), "cache")
  expect_error(build_network(dir, cache = "yes"), "cache")
})
