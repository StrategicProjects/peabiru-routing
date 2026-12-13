# The tests of this directory compare the installed peabiru with r5r running
# on the same machine. They are repository tooling, not part of the R
# package: tools/r5r_parity.R runs them (the step of
# .github/workflows/r5r-parity.yml, on Linux, Windows and macOS).
#
# Where r5r cannot run (no r5r, sf or data.table, no sample data, no Java 21
# or R5 jar) a test is skipped. When the environment variable
# PEABIRU_REQUIRE_R5R is "true" (the workflow) each of these is an error
# instead, so that a broken setup cannot pass as a run of skipped tests.
require_r5r <- function() identical(Sys.getenv("PEABIRU_REQUIRE_R5R"), "true")

skip_without_r5r <- function(condition, message) {
  if (!isTRUE(condition)) return(invisible(TRUE))
  if (require_r5r()) stop(message, " (PEABIRU_REQUIRE_R5R is \"true\")", call. = FALSE)
  skip(message)
}

# The r5r sample directory `city` (inst/extdata of r5r), checking that r5r
# and the other packages are there; skips (or fails) otherwise.
r5r_sample <- function(city = "spo", packages = character()) {
  for (p in c("r5r", packages)) {
    skip_without_r5r(!requireNamespace(p, quietly = TRUE), paste0("{", p, "} is not installed"))
  }
  if (require_r5r()) {
    v <- as.character(utils::packageVersion("r5r"))
    skip_without_r5r(v != "2.5.0", paste0("r5r ", v, " found; the parity tests need r5r 2.5.0"))
  }
  src <- system.file("extdata", city, package = "r5r")
  pbf <- file.path(src, paste0(city, "_osm.pbf"))
  skip_without_r5r(!file.exists(pbf), "r5r sample data not found")
  src
}

# r5r's network on `dir`, or a skip (an error) when r5r cannot build it.
r5r_network_or_skip <- function(dir) {
  if (is.null(getOption("java.parameters"))) options(java.parameters = "-Xmx2G")
  why <- NULL
  r5 <- tryCatch(
    suppressMessages(r5r::build_network(dir)),
    error = function(e) {
      why <<- conditionMessage(e)
      NULL
    }
  )
  skip_without_r5r(is.null(r5), paste0(
    "r5r could not build a network (Java 21 or the R5 jar missing?): ", why
  ))
  r5
}

# The comparisons are made under options(peabiru.output = "data.table"),
# with which peabiru's results have the classes of r5r's, so that
# identical() covers class and attributes. data.table's ".internal.selfref"
# is a pointer to the table itself, never identical between two tables: it
# is left out (in every table of a list).
no_selfref <- function(x) {
  if (is.list(x) && !is.data.frame(x)) return(lapply(x, no_selfref))
  attr(x, ".internal.selfref") <- NULL
  x
}
expect_identical_r5r <- function(pb, r5) {
  expect_identical(no_selfref(pb), no_selfref(r5))
}

# ---- what the package's own tests give through their helpers ---------------

# The small network shipped with peabiru, and the rasters of its tests
# (r/tests/testthat/fixtures, read from the checkout).
fixture_path <- function() system.file("extdata/spo", package = "peabiru")

fixture_points <- function() {
  read.csv(file.path(fixture_path(), "spo_points.csv"),
           colClasses = c(id = "character"))
}

package_fixture <- function(file) {
  dir <- Sys.getenv("PEABIRU_R_FIXTURES")
  if (!nzchar(dir)) {
    dir <- file.path(testthat::test_path(), "..", "..", "..", "r", "tests", "testthat", "fixtures")
  }
  path <- file.path(dir, file)
  if (!file.exists(path)) {
    stop("fixture '", file, "' not found in '", dir, "'; run from a checkout of the ",
         "repository or set PEABIRU_R_FIXTURES", call. = FALSE)
  }
  normalizePath(path)
}

# options(peabiru.output = kind) until the calling test (or function) ends.
local_output <- function(kind, frame = parent.frame()) {
  old <- options(peabiru.output = kind)
  do.call(on.exit, list(bquote(options(.(old))), add = TRUE, after = FALSE), envir = frame)
  invisible(old)
}

# options(peabiru.isochrone_repair = how) until the calling test (or function) ends.
local_isochrone_repair <- function(how, frame = parent.frame()) {
  old <- options(peabiru.isochrone_repair = how)
  do.call(on.exit, list(bquote(options(.(old))), add = TRUE, after = FALSE), envir = frame)
  invisible(old)
}

departure <- as.POSIXct("2019-05-13 14:00:00", tz = "America/Sao_Paulo")

# ---- detailed itineraries: the walk off the street ---------------------------

# peabiru's detailed_itineraries() against r5r's: identical, class and
# attributes included, but for the walk off the street (the difference
# "itineraries-off-street" of the comparison pages). A point away from the
# streets is reached on foot from where it meets the nearest street; r5r's
# itineraries count that walk at the origin of a direct trip only, peabiru's
# at both ends. The relation checked, row by row, for the four columns that
# change (r5r's value is then replaced by peabiru's and everything else must
# be identical):
#
# - a direct trip (one leg by a street mode): `segment_duration` and
#   `total_duration` are r5r's plus the walk from the street to the
#   destination at `walk_speed` (to 0.1 minute, the rounding of both, plus
#   two seconds for the planar length R5 times against the haversine one
#   find_snap() reports); `distance` and `total_distance` are r5r's plus the
#   lines from the origin and from the destination to where they meet the
#   street (find_snap()'s `distance`), to 1 m;
# - the first leg of a public transport trip, when by a street mode:
#   `distance` is r5r's plus the line from the origin to the street, and
#   `total_distance` with it; the durations are r5r's;
# - every other leg: r5r's.
#
# A pair's options may differ in one way only: a direct trip of r5r's that
# peabiru drops, either because the walk at the destination takes it beyond
# `limit` minutes, or because (with `shortest_path`) public transport is
# then faster, which is checked too. Returns the number of rows whose
# columns changed, invisibly.
expect_itineraries_r5r <- function(pb, r5, network, street_mode, walk_speed = 3.6,
                                   limit = Inf) {
  street <- c("WALK", "BICYCLE", "CAR")
  tol_min <- 0.1 + 2 / 60 + 1e-9
  tol_m <- 1 + 1e-9
  key_pair <- function(x) paste(x$from_id, x$to_id, sep = "\r")
  # the off-street lines of every point, metres, by its coordinates
  pts <- unique(rbind(
    data.frame(lat = c(r5$from_lat, pb$from_lat), lon = c(r5$from_lon, pb$from_lon)),
    data.frame(lat = c(r5$to_lat, pb$to_lat), lon = c(r5$to_lon, pb$to_lon))
  ))
  pts$id <- as.character(seq_len(nrow(pts)))
  off_m <- numeric()
  if (nrow(pts) > 0) {
    old <- options(peabiru.output = "data.frame")
    on.exit(options(old), add = TRUE)
    s <- find_snap(network, pts, mode = street_mode)
    off_m <- stats::setNames(s$distance, paste(pts$lat, pts$lon))
  }
  off <- function(lat, lon) unname(off_m[paste(lat, lon)])
  is_direct <- function(x) {
    k <- paste(key_pair(x), x$option)
    n <- table(k)[k]
    as.vector(n) == 1 & x$mode %in% street
  }
  # pairs whose options differ: r5r's direct trip gone from peabiru's
  opts <- function(x) {
    k <- key_pair(x)
    vapply(split(paste(x$option, x$segment, x$mode), k), paste, "", collapse = ";")
  }
  a <- opts(pb)
  b <- opts(r5)
  drop_r5 <- logical(nrow(r5))
  drop_pb <- logical(nrow(pb))
  r5_direct <- is_direct(r5)
  for (k in union(names(a), names(b))) {
    if (identical(a[k], b[k])) next
    rows <- which(key_pair(r5) == k)
    d <- rows[r5_direct[rows]]
    expect_length(d, 1)
    if (length(d) != 1) next
    late <- r5$total_duration[d] + off(r5$to_lat[d], r5$to_lon[d]) / (walk_speed / 3.6) / 60
    other <- which(key_pair(pb) == k)
    if (r5$option[d] == 1L && length(rows) == 1L && length(other) > 0) {
      # the direct trip was r5r's fastest; public transport is faster now
      expect_false(any(is_direct(pb)[other]))
      expect_lte(pb$total_duration[other[1]], late + tol_min)
      expect_gte(pb$total_duration[other[1]] + tol_min, r5$total_duration[d])
      drop_r5[rows] <- TRUE
      drop_pb[other] <- TRUE
    } else {
      # beyond the limit: the other options are r5r's, one place up
      expect_gte(late + tol_min, limit)
      drop_r5[d] <- TRUE
      later <- rows[r5$option[rows] > r5$option[d]]
      r5$option[later] <- r5$option[later] - 1L
    }
  }
  # (a plain data.frame keeps the row names of the rows left: number them
  # again, as peabiru's own result would be)
  renumber <- function(x) {
    if (!inherits(x, "data.table")) row.names(x) <- NULL
    x
  }
  if (any(drop_r5)) r5 <- renumber(r5[!drop_r5, ])
  if (any(drop_pb)) pb <- renumber(pb[!drop_pb, ])
  expect_identical(paste(key_pair(pb), pb$option, pb$segment, pb$mode),
                   paste(key_pair(r5), r5$option, r5$segment, r5$mode))
  if (nrow(pb) != nrow(r5)) return(invisible(NA))
  direct <- is_direct(r5)
  first <- !direct & r5$segment == 1L & r5$mode %in% street
  o_m <- off(r5$from_lat, r5$from_lon)
  d_m <- off(r5$to_lat, r5$to_lon)
  d_min <- d_m / (walk_speed / 3.6) / 60
  near <- function(x, y, tol) all(abs(x - y) <= tol)
  # per option: the change of its total distance (that of its changed leg)
  extra_m <- ifelse(direct, o_m + d_m, ifelse(first, o_m, 0))
  opt <- paste(key_pair(r5), r5$option)
  extra_total <- tapply(extra_m, opt, sum)[opt]
  extra_time <- tapply(ifelse(direct, d_min, 0), opt, sum)[opt]
  expect_true(near(pb$segment_duration[direct], r5$segment_duration[direct] + d_min[direct], tol_min))
  expect_identical(pb$segment_duration[!direct], r5$segment_duration[!direct])
  expect_true(near(pb$total_duration, r5$total_duration + extra_time, tol_min))
  expect_identical(pb$total_duration[extra_time == 0], r5$total_duration[extra_time == 0])
  changed <- direct | first
  expect_true(near(pb$distance[changed], r5$distance[changed] + extra_m[changed], tol_m))
  expect_identical(pb$distance[!changed], r5$distance[!changed])
  expect_true(near(pb$total_distance, r5$total_distance + extra_total, tol_m))
  n <- sum(pb$segment_duration != r5$segment_duration | pb$distance != r5$distance)
  for (col in c("segment_duration", "total_duration", "distance", "total_distance")) {
    r5[[col]] <- pb[[col]]
  }
  expect_identical_r5r(pb, r5)
  invisible(n)
}

# The files of detailed_itineraries(output_dir = ) of peabiru and r5r: the
# same file names and header lines, and the rows read as text identical but
# for the walk off the street, as expect_itineraries_r5r() checks it (the
# numbers it compares are read as numbers; every other column must be the
# same text).
expect_itinerary_files_r5r <- function(dir_pb, dir_r5, network, street_mode, ...) {
  files <- list.files(dir_r5)
  # peabiru writes no file for a pair whose only trip the walk at the
  # destination takes beyond the limit (checked as for the rows below)
  expect_true(all(list.files(dir_pb) %in% files))
  num <- c("from_lat", "from_lon", "to_lat", "to_lon", "total_duration", "total_distance",
           "segment_duration", "distance")
  int <- c("option", "segment")
  read <- function(path) {
    x <- utils::read.csv(path, colClasses = "character", check.names = FALSE)
    for (col in intersect(num, names(x))) x[[col]] <- as.numeric(x[[col]])
    for (col in intersect(int, names(x))) x[[col]] <- as.integer(x[[col]])
    x
  }
  for (f in files) {
    a <- file.path(dir_pb, f)
    b <- file.path(dir_r5, f)
    y <- read(b)
    if (!file.exists(a)) {
      expect_itineraries_r5r(y[0, ], y, network, street_mode, ...)
      next
    }
    expect_identical(readLines(a, n = 1), readLines(b, n = 1))
    expect_itineraries_r5r(read(a), y, network, street_mode, ...)
  }
}

# For the scripts of bench/compare (outside testthat): whether peabiru's
# itineraries `pb` match r5r's `r5` for the arguments `args` of the call as
# expect_itineraries_r5r() checks them, printing the failure when not.
# `files = TRUE` compares two output_dir directories instead.
itineraries_match_r5r <- function(pb, r5, network, args, files = FALSE) {
  street <- intersect(toupper(args$mode), c("WALK", "BICYCLE", "CAR"))
  street <- if (length(street)) street[1] else "WALK"
  walk <- if (is.null(args$walk_speed)) 3.6 else args$walk_speed
  limit <- if (is.null(args$max_trip_duration)) 120 else args$max_trip_duration
  if (length(args$mode) == 1 || all(toupper(args$mode) %in% c("WALK", "BICYCLE", "CAR"))) {
    m <- switch(street, WALK = args$max_walk_time, BICYCLE = args$max_bike_time,
                CAR = args$max_car_time)
    if (!is.null(m)) limit <- min(limit, m)
  }
  tryCatch({
    if (files) {
      expect_itinerary_files_r5r(pb, r5, network, street, walk_speed = walk, limit = limit)
    } else {
      expect_itineraries_r5r(pb, r5, network, street, walk_speed = walk, limit = limit)
    }
    TRUE
  }, error = function(e) {
    message(conditionMessage(e))
    FALSE
  })
}
