# The small network shipped with the package: a crop of the Sao Paulo
# sample data of the r5r project (streets around Avenida Paulista and the
# SPTrans frequency-based GTFS), with 27 points.
fixture_path <- function() system.file("extdata/spo", package = "peabiru")

fixture_network <- local({
  network <- NULL
  function() {
    if (is.null(network)) network <<- build_network(fixture_path(), n_threads = 2)
    network
  }
})

fixture_points <- function() {
  read.csv(file.path(fixture_path(), "spo_points.csv"),
           colClasses = c(id = "character"))
}

# options(peabiru.output = kind) until the calling test (or function) ends.
local_output <- function(kind, frame = parent.frame()) {
  old <- options(peabiru.output = kind)
  do.call(on.exit, list(bquote(options(.(old))), add = TRUE, after = FALSE), envir = frame)
  invisible(old)
}

departure <- as.POSIXct("2019-05-13 14:00:00", tz = "America/Sao_Paulo")

# sf::sf_use_s2(on) until the calling test (or function) ends.
local_s2 <- function(on, frame = parent.frame()) {
  old <- suppressMessages(sf::sf_use_s2(on))
  do.call(on.exit, list(bquote(suppressMessages(sf::sf_use_s2(.(old)))), add = TRUE, after = FALSE),
          envir = frame)
  invisible(old)
}

# options(peabiru.isochrone_repair = how) until the calling test (or function) ends.
local_isochrone_repair <- function(how, frame = parent.frame()) {
  old <- options(peabiru.isochrone_repair = how)
  do.call(on.exit, list(bquote(options(.(old))), add = TRUE, after = FALSE), envir = frame)
  invisible(old)
}

# A network with a scheduled timetable (the fixture's is frequency-based):
# the Porto Alegre sample data, in the directory PEABIRU_POA names (a
# .pbf and its GTFS .zip files, nothing else). Not shipped: the tests that
# need it are skipped without the variable.
poa_network <- local({
  network <- NULL
  function() {
    path <- Sys.getenv("PEABIRU_POA")
    if (!nzchar(path)) testthat::skip("PEABIRU_POA is not set")
    if (is.null(network)) network <<- build_network(path, n_threads = 2)
    network
  }
})

# `n` points spread over the middle of the area of a network.
points_within <- function(network, n) {
  b <- street_network_bbox(network, output = "vector")
  k <- seq_len(n)
  # two incommensurate steps fill the rectangle evenly, without a seed
  fx <- (k * 0.6180339887) %% 1
  fy <- (k * 0.7548776662) %% 1
  data.frame(id = as.character(k),
             lon = b[["xmin"]] + (0.3 + 0.4 * fx) * (b[["xmax"]] - b[["xmin"]]),
             lat = b[["ymin"]] + (0.3 + 0.4 * fy) * (b[["ymax"]] - b[["ymin"]]))
}

# The sample network with the names of its streets.
named_network <- local({
  network <- NULL
  function() {
    if (is.null(network)) {
      network <<- build_network(fixture_path(), n_threads = 2, street_names = TRUE)
    }
    network
  }
})
