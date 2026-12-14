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

# Travel times that involve a car, against r5r's: the relation of
# car_relation() (bench/compare/car_relation.R; the difference
# "car-turn-at-destination"): peabiru counts the turn from the last street
# onto the destination's street segment, so a car time is r5r's minute less
# one to plus two. `car_limit`: max_car_time of a car leg to or from public
# transport, which the turn can take a leg over. `restricted`: a network
# with turn restrictions (see car_relation()). Returns the counts of each
# difference, invisibly (printed with PEABIRU_PARITY_CAR_REPORT set).
# (from bench/compare/testthat under testthat; from the repository's root or
# from bench/compare when a script of bench/compare sources this file)
car_relation_file <- c(file.path("..", "car_relation.R"),
                       file.path("bench", "compare", "car_relation.R"), "car_relation.R")
source(car_relation_file[file.exists(car_relation_file)][1], local = TRUE)
rm(car_relation_file)
expect_car_times_r5r <- function(pb, r5, limit = 120, car_limit = NULL, min_equal = 0.5,
                                 restricted = FALSE) {
  rel <- car_relation(no_selfref(pb), no_selfref(r5), limit, car_limit, min_equal, restricted)
  expect(length(rel) == 0, paste(c("car times against r5r's:", rel), collapse = "\n  "))
  if (nzchar(Sys.getenv("PEABIRU_PARITY_CAR_REPORT"))) message("car times: ", car_relation_counts(rel))
  invisible(attr(rel, "counts"))
}

# Travel times by bicycle, against r5r's: the relation of
# bicycle_relation() (bench/compare/bicycle_relation.R; the difference
# "bicycle-end-parts"): peabiru walks the parts of the street segments at
# the two ends of a trip that a cyclist may not ride at `max_lts`, so a
# bicycle time is r5r's where neither point has such a part (and always
# with max_lts = 4), and otherwise r5r's or later by at most the extra
# seconds of those parts (with public transport: r5r's or later). `network`
# is peabiru's network and `args` the call's arguments (origins,
# destinations, mode, walk_speed, bike_speed, max_lts, new_lts).
# Accessibility is r5r's or lower. Returns the counts, invisibly (printed
# with PEABIRU_PARITY_CAR_REPORT set).
bicycle_relation_file <- c(file.path("..", "bicycle_relation.R"),
                           file.path("bench", "compare", "bicycle_relation.R"),
                           "bicycle_relation.R")
source(bicycle_relation_file[file.exists(bicycle_relation_file)][1], local = TRUE)
rm(bicycle_relation_file)
expect_bicycle_times_r5r <- function(pb, r5, network, args, limit = 120, min_equal = 0.25) {
  pb <- no_selfref(pb)
  r5 <- no_selfref(r5)
  if ("accessibility" %in% names(r5)) {
    rel <- bicycle_accessibility_relation(pb, r5)
  } else {
    pts <- bicycle_points(args)
    ends <- bicycle_ends_of(network, pts, args)
    limit <- min(limit, bicycle_limit(args))
    rel <- bicycle_relation(pb, r5, ends, limit = limit, transit = has_transit(args$mode),
                            min_equal = min_equal)
  }
  expect(length(rel) == 0, paste(c("bicycle times against r5r's:", rel), collapse = "\n  "))
  if (nzchar(Sys.getenv("PEABIRU_PARITY_CAR_REPORT"))) {
    message("bicycle times: ", bicycle_relation_counts(rel))
  }
  invisible(attr(rel, "counts"))
}

# expect_car_times_r5r() for the street modes in `mode` and `mode_egress`
# that include a car, expect_bicycle_times_r5r() where the bicycle is the
# mode of the direct trip or of the access below max_lts = 4 (`network` and
# `args` given), expect_identical_r5r() otherwise.
expect_r5r_by_mode <- function(pb, r5, mode, mode_egress = NULL, limit = 120,
                               car_limit = NULL, network = NULL, args = NULL) {
  if ("CAR" %in% toupper(c(mode, mode_egress))) {
    expect_car_times_r5r(pb, r5, limit, car_limit)
  } else if (!is.null(args) && bicycle_changes(mode, args)) {
    expect_bicycle_times_r5r(pb, r5, network, args, limit)
  } else {
    expect_identical_r5r(pb, r5)
  }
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
#
# A direct trip by car is the fastest route in peabiru (the difference
# "itineraries-car-fastest"); r5r's search returns slower routes for many
# pairs. A direct trip between two points on the same street segment goes
# straight along it in peabiru, by every street mode, where r5r's goes to an
# end of the segment and back (the difference "itineraries-same-segment").
# Before the relation above, each pair's direct trip is checked by
# expect_direct_faster() (below) and, where peabiru's is faster than r5r's,
# taken out of both (with what it changes: r5r's public transport trip that
# peabiru's faster trip replaces). `args` (the call's arguments) and
# `r5r_network` give the travel-time matrices those trips are checked
# against. The counts of that check are the attribute "car" of the result.
expect_itineraries_r5r <- function(pb, r5, network, street_mode, walk_speed = 3.6,
                                   limit = Inf, args = list(), r5r_network = NULL) {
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
  car <- NULL
  direct_mode <- intersect(toupper(street_mode), street)
  direct_mode <- if (length(direct_mode)) direct_mode[1] else "WALK"
  bike_access <- bicycle_access_pairs(pb, r5, network, args, direct_mode, key_pair, tol_min)
  if (length(bike_access$keys)) {
    pb <- bike_access$pb
    r5 <- bike_access$r5
  }
  checked <- expect_direct_faster(pb, r5, network, direct_mode, walk_speed, limit, args,
                                  r5r_network, off, key_pair, is_direct, tol_min)
  pb <- checked$pb
  r5 <- checked$r5
  car <- checked$counts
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
      # (by bicycle, than peabiru's direct trip, which may be slower than
      # r5r's: see expect_direct_faster())
      expect_false(any(is_direct(pb)[other]))
      if (direct_mode != "BICYCLE") expect_lte(pb$total_duration[other[1]], late + tol_min)
      expect_gte(pb$total_duration[other[1]] + tol_min, r5$total_duration[d])
      drop_r5[rows] <- TRUE
      drop_pb[other] <- TRUE
    } else {
      # beyond the limit: the other options are r5r's, one place up (by
      # bicycle, a walked part of an end segment can take the trip beyond:
      # peabiru's matrix, which the trip takes to the minute, is then
      # within a minute of the limit)
      if (direct_mode == "BICYCLE") {
        m <- street_matrix_minutes(r5[d, ], "BICYCLE", network, r5r_network, args, walk_speed)
        expect_true(isTRUE(m + 1 >= limit) || late + tol_min >= limit)
      } else {
        expect_gte(late + tol_min, limit)
      }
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
  invisible(structure(n, car = car))
}

# ---- detailed itineraries: bicycle access ------------------------------------

# Public transport itineraries reached by bicycle (`direct_mode` "BICYCLE",
# public transport in args$mode, max_lts below 4) from an origin with a walked
# end part (the difference "bicycle-end-parts"): the bicycle leg to the first
# stop walks that part, so its duration, and possibly the vehicles boarded,
# differ from r5r's. These pairs are taken out of both tables, and their
# options are not compared. The travel-time matrices only grow
# (bicycle_relation.R checks them), but the itineraries do not follow: a
# slower direct bicycle trip can leave options with public transport that
# r5r's dominates (with the fallback of itinerary_fallback.R on r5r's Porto
# Alegre sample, 2 pairs have such options in peabiru's table only), and the
# itineraries of both packages are not the fastest trips (on that sample, with
# the lines of poa_ls_lts.rds, an itinerary left at 14:09 and arrived at
# 14:42.9 in r5r and in peabiru before the change, while the matrix had a trip
# from 14:09 arriving at 14:40.1; walking the end part drops that trip, and
# the itinerary then finds one from 14:07 arriving at 14:40.2). With
# PEABIRU_PARITY_CAR_REPORT set, the pairs whose earliest arrival
# (departure_time + total_duration) with public transport is before r5r's, and
# those with public transport in peabiru's only, are counted. Returns the
# tables left and the keys taken out.
bicycle_access_pairs <- function(pb, r5, network, args, direct_mode, key_pair, tol_min) {
  none <- list(pb = pb, r5 = r5, keys = character())
  if (direct_mode != "BICYCLE" || !has_transit(args$mode) || is.null(network) ||
      !bicycle_changes(args$mode, args)) {
    return(none)
  }
  o <- unique(rbind(data.frame(lat = pb$from_lat, lon = pb$from_lon),
                    data.frame(lat = r5$from_lat, lon = r5$from_lon)))
  if (nrow(o) == 0) return(none)
  o$id <- paste(o$lat, o$lon)
  ends <- bicycle_ends_of(network, o, args)
  walked <- ends$id[ends$forward %in% "W" | ends$backward %in% "W"]
  key_o <- function(x) paste(x$from_lat, x$from_lon) %in% walked
  keys <- unique(c(key_pair(pb)[key_o(pb)], key_pair(r5)[key_o(r5)]))
  if (!length(keys)) return(none)
  # the earliest arrival of the options with public transport
  best <- function(x) {
    k <- key_pair(x)
    ko <- paste(k, x$option)
    pt <- ko %in% ko[!toupper(x$mode) %in% c("WALK", "BICYCLE", "CAR")]
    use <- k %in% keys & pt
    if (!any(use)) return(stats::setNames(numeric(), character()))
    dep <- vapply(strsplit(as.character(x$departure_time[use]), ":", fixed = TRUE),
                  function(v) sum(as.numeric(v) * c(60, 1, 1 / 60)), 0)
    tapply(dep + x$total_duration[use], k[use], min)
  }
  a <- best(pb)
  b <- best(r5)
  if (nzchar(Sys.getenv("PEABIRU_PARITY_CAR_REPORT"))) {
    both <- intersect(names(a), names(b))
    early <- both[a[both] < b[both] - tol_min]
    message("bicycle access: ", length(keys), " pairs from walked origins, ", length(early),
            " arriving before r5r's, ", length(setdiff(names(a), names(b))),
            " with public transport in peabiru's only")
  }
  renumber <- function(x) {
    x <- x[!key_pair(x) %in% keys, ]
    if (!inherits(x, "data.table")) row.names(x) <- NULL
    x
  }
  list(pb = renumber(pb), r5 = renumber(r5), keys = keys)
}

# ---- detailed itineraries: faster direct trips ------------------------------

# The direct trips of peabiru against r5r's where peabiru's may be faster:
# by car, the fastest route (the difference "itineraries-car-fastest"),
# where r5r's search is not exact and often returns a slower, longer one;
# by every street mode, between two points on the same street segment, the
# trip straight along the segment (the difference "itineraries-same-segment"),
# where r5r's goes to an end of the segment and back; by bicycle, the parts
# of the end segments a cyclist may not ride are walked (the difference
# "bicycle-end-parts"), where r5r's rides those at the origin. Per pair with
# a direct trip by `mode`, `late` being r5r's duration plus the walk from
# the street to the destination (as expect_itineraries_r5r() adds it):
#
# - peabiru's is never slower, but by bicycle: its duration is at most
#   `late` (to the tolerance `tol_min` of expect_itineraries_r5r());
# - where peabiru's takes r5r's route (its duration is `late` to the
#   tolerance, its distance r5r's plus the walks off the street, and its
#   line and ways, where the result has them, r5r's), the trip is left to
#   expect_itineraries_r5r(), which requires every column but the walk off
#   the street to be r5r's;
# - where peabiru's is faster, or takes another route as fast to the
#   tolerance (by car; or along one segment, a few seconds faster than
#   r5r's detour), or where only peabiru has one (r5r's slower trip was
#   beyond the limit, or slower than public transport with
#   `shortest_path`), it must agree with peabiru's travel-time matrix by
#   that mode for the pair (itself checked against r5r's: identical on
#   foot; by bicycle in the relation of expect_bicycle_times_r5r(), since
#   peabiru walks the parts of the end segments a cyclist may not ride; by
#   car in the relation of expect_car_times_r5r(), since peabiru's counts
#   the turn onto the destination's street segment):
#   - on foot, the trip must run along one street segment
#     (along_one_segment(): its line runs on one street edge from where the
#     origin meets the street, as find_snap() gives it, to where the
#     destination does) and takes the matrix's seconds, which go along the
#     segment too: its minutes are the matrix's to one minute up (the
#     matrix rounds its seconds down to the minute);
#   - by bicycle, any route: it takes the matrix's seconds (the parts of
#     the segments at the two ends timed alike, ridden or walked as the
#     segment lets a cyclist travel them, and straight along one segment
#     too), so its minutes are the matrix's to one minute up;
#   - by car, any route: at most the matrix's minutes plus a minute and
#     the rounding of total_duration; away from the origin's segment at
#     least the matrix's minutes less that rounding, along one segment at
#     least the matrix's minutes less one. Away from the destination's
#     segment the matrix counts the seconds the itinerary does (the turn
#     onto the segment included; inside turn restrictions it keeps the
#     fastest state too), but for a second of rounding on the partial edge
#     (the itinerary is never faster); along one segment the matrix goes
#     straight along it too, at the speed of the segment's forward
#     direction where the itinerary takes the speed of the direction driven
#     (the same seconds where both are the same; the minute below where the
#     direction driven is faster); the matrix rounds down to the minute (up
#     to 1 minute).
#   These trips (and the public transport trips of r5r's they replace, which
#   must then be slower) are taken out of both before the strict comparison.
#
# Returns the tables left and the counts: pairs on r5r's route, on another
# (and of these, as fast, and along one segment), and only in peabiru, and
# the minutes peabiru saves.
expect_direct_faster <- function(pb, r5, network, mode, walk_speed, limit, args, r5r_network,
                                 off, key_pair, is_direct, tol_min) {
  pd <- which(is_direct(pb) & pb$mode == mode)
  rd <- which(is_direct(r5) & r5$mode == mode)
  kp <- key_pair(pb)
  kr <- key_pair(r5)
  drop_pb <- logical(nrow(pb))
  drop_r5 <- logical(nrow(r5))
  check <- integer() # peabiru's rows to check against the matrices
  saved <- numeric()
  n_equal <- 0L
  n_tie <- 0L
  n_only <- 0L
  for (i in pd) {
    j <- rd[kr[rd] == kp[i]]
    if (length(j) == 0) {
      n_only <- n_only + 1L
      check <- c(check, i)
      next
    }
    late <- r5$total_duration[j] + off(r5$to_lat[j], r5$to_lon[j]) / (walk_speed / 3.6) / 60
    # by bicycle, a part of an end segment walked may make peabiru's slower
    # (checked against the matrix below)
    if (mode != "BICYCLE") expect_lte(pb$total_duration[i], late + tol_min)
    as_fast <- abs(pb$total_duration[i] - late) <= tol_min
    # the same route: the same time and length, and the same line and
    # ways where the result has them
    extra <- off(r5$from_lat[j], r5$from_lon[j]) + off(r5$to_lat[j], r5$to_lon[j])
    same_route <- as_fast &&
      abs(pb$total_distance[i] - r5$total_distance[j] - extra) <= 1 + 1e-9 &&
      all(vapply(intersect(c("geometry", "osm_id_list", "edge_id_list"), names(r5)),
                 function(col) identical(pb[[col]][i], r5[[col]][j]), TRUE))
    if (same_route) {
      n_equal <- n_equal + 1L
      next
    }
    if (as_fast) n_tie <- n_tie + 1L
    saved <- c(saved, late - pb$total_duration[i])
    check <- c(check, i)
    drop_r5[j] <- TRUE
  }
  drop_pb[check] <- TRUE
  # r5r's public transport trips that peabiru's faster trip replaces (with
  # shortest_path the fastest trip alone is kept): slower than it
  for (i in check) {
    if (any(!drop_pb[kp == kp[i]])) next
    rows <- which(kr == kp[i] & !drop_r5)
    if (length(rows) == 0) next
    expect_true(all(r5$total_duration[rows] + tol_min >= pb$total_duration[i]))
    drop_r5[rows] <- TRUE
  }
  n_along <- 0L
  if (length(check)) {
    m <- street_matrix_minutes(pb[check, ], mode, network, r5r_network, args, walk_speed)
    t <- pb$total_duration[check]
    along <- along_one_segment(pb[check, ], mode, network, args)
    n_along <- sum(along)
    up_to_minute <- t >= m - 1e-9 & t <= m + 1 + 1e-9
    # by car: the matrix's seconds but for a second of rounding, never
    # fewer (along one segment, the speed of the direction driven: the
    # minute below); the matrix rounds down to whole minutes and
    # total_duration is rounded to a tenth
    car_bound <- t >= m - ifelse(along, 1, 0.05) - 1e-9 & t <= m + 1 + 0.05 + 1 / 60 + 1e-9
    ok <- !is.na(m) & switch(mode,
      CAR = car_bound,
      WALK = along & up_to_minute,
      BICYCLE = up_to_minute
    )
    if (!all(ok)) {
      bad <- which(!ok)
      message(tolower(mode), " trips against the matrix: ", paste0(
        pb$from_id[check][bad], "->", pb$to_id[check][bad], " ", t[bad], " min, matrix ",
        m[bad], ifelse(along[bad], " (along one segment)", ""), collapse = "; "))
    }
    expect_true(all(ok))
  }
  # options after a dropped one move up
  renumber <- function(x, drop, k) {
    for (r in which(drop)) {
      later <- which(k == k[r] & x$option > x$option[r] & !drop)
      x$option[later] <- x$option[later] - 1L
    }
    x <- x[!drop, ]
    if (!inherits(x, "data.table")) row.names(x) <- NULL
    x
  }
  # one option per dropped direct trip (a single row each)
  pb <- renumber(pb, drop_pb, kp)
  r5_direct_drop <- drop_r5 & is_direct(r5)
  r5_other_drop <- drop_r5 & !r5_direct_drop
  r5 <- renumber(r5, r5_direct_drop, kr)
  other <- r5_other_drop[!r5_direct_drop]
  if (any(other)) {
    r5 <- r5[!other, ]
    if (!inherits(r5, "data.table")) row.names(r5) <- NULL
  }
  counts <- list(equal = n_equal, other_route = length(saved), same_time = n_tie,
                 only_peabiru = n_only, along_segment = n_along, saved_min = saved)
  if (nzchar(Sys.getenv("PEABIRU_PARITY_CAR_REPORT"))) {
    message(sprintf(paste(
      "%s direct trips: %d as r5r's; %d by another route (%d as fast, to the tolerance;",
      "the others faster by median %.1f, max %.1f min); %d only in peabiru;",
      "%d of the faster or only along one street segment"),
      mode, n_equal, length(saved), n_tie,
      if (any(saved > tol_min)) stats::median(saved[saved > tol_min]) else 0,
      if (length(saved)) max(saved) else 0, n_only, n_along))
  }
  list(pb = pb, r5 = r5, counts = counts)
}

# The street arguments of a call `args` that a travel-time matrix or a
# street-mode itinerary of the same pairs takes.
street_args <- function(args) {
  keep <- c("walk_speed", "bike_speed", "max_lts", "new_carspeeds", "carspeed_scale", "new_lts")
  a <- args[intersect(keep, names(args))]
  a$departure_datetime <- if (is.null(args$departure_datetime)) departure
                          else args$departure_datetime
  a
}

# The travel-time matrix by `mode` (minutes) of peabiru and of r5r for the
# pairs of the rows `x`, with the street arguments of the call `args`; r5r's
# (when `r5r_network` is given) identical on foot, by bicycle in the
# relation of expect_bicycle_times_r5r() and by car in that of
# expect_car_times_r5r() to peabiru's.
street_matrix_minutes <- function(x, mode, network, r5r_network, args, walk_speed) {
  pts <- unique(data.frame(lat = c(x$from_lat, x$to_lat), lon = c(x$from_lon, x$to_lon)))
  pts$id <- paste(pts$lat, pts$lon)
  a <- c(list(origins = pts, destinations = pts, mode = mode, max_trip_duration = 300L),
         street_args(args))
  a$walk_speed <- walk_speed
  old <- options(peabiru.output = "data.frame")
  on.exit(options(old), add = TRUE)
  m <- suppressWarnings(do.call(travel_time_matrix, c(list(network), a)))
  if (!is.null(r5r_network)) {
    r <- as.data.frame(suppressWarnings(do.call(
      r5r::travel_time_matrix, c(list(r5r_network), a, progress = FALSE))))
    if (mode == "CAR") {
      # peabiru's counts the turn onto the destination's street segment
      expect_car_times_r5r(m, r, limit = a$max_trip_duration, min_equal = 0)
    } else if (bicycle_changes(mode, a)) {
      # peabiru's walks the parts of the end segments a cyclist may not ride
      expect_bicycle_times_r5r(m, r, network, a, limit = a$max_trip_duration, min_equal = 0)
    } else {
      key <- function(y) paste(y$from_id, y$to_id, sep = "\r")
      both <- merge(data.frame(k = key(m), a = m$travel_time_p50),
                    data.frame(k = key(r), b = r$travel_time_p50), by = "k", all = TRUE)
      expect_identical(both$a, both$b)
    }
  }
  want <- paste(paste(x$from_lat, x$from_lon), paste(x$to_lat, x$to_lon), sep = "\r")
  have <- paste(m$from_id, m$to_id, sep = "\r")
  as.numeric(m$travel_time_p50[match(want, have)])
}

# Whether the direct trip by `mode` of each pair of the rows `x` (origins and
# destinations as `from_lat`, ..., `to_lon`) runs along one street segment:
# peabiru's itinerary of the pair, with its line and edges, is one street
# edge long and its line starts where find_snap() links the origin and ends
# where it links the destination (so that both points meet that segment).
# Needs sf (the lines).
along_one_segment <- function(x, mode, network, args) {
  if (nrow(x) == 0) return(logical())
  n <- nrow(x)
  o <- data.frame(id = paste0("o", seq_len(n)), lat = x$from_lat, lon = x$from_lon)
  d <- data.frame(id = paste0("d", seq_len(n)), lat = x$to_lat, lon = x$to_lon)
  old <- options(peabiru.output = "data.frame")
  on.exit(options(old), add = TRUE)
  a <- c(list(origins = o, destinations = d, mode = mode, osm_link_ids = TRUE,
              max_trip_duration = 300L, max_walk_time = 300L, max_bike_time = 300L,
              max_car_time = 300L, n_threads = 2L), street_args(args))
  it <- suppressWarnings(do.call(detailed_itineraries, c(list(network), a)))
  so <- find_snap(network, o, mode = mode)
  sd <- find_snap(network, d, mode = mode)
  xy <- sf::st_coordinates(sf::st_geometry(it))
  near <- function(p, lon, lat) abs(p[1] - lon) < 1e-6 && abs(p[2] - lat) < 1e-6
  vapply(seq_len(n), function(k) {
    r <- which(it$from_id == o$id[k])
    if (length(r) != 1) return(FALSE)
    edges <- it$edge_id_list[r]
    if (!grepl("^\\[[0-9]+\\]$", edges)) return(FALSE)
    line <- xy[xy[, "L1"] == r, c("X", "Y"), drop = FALSE]
    near(line[1, ], so$snap_lon[k], so$snap_lat[k]) &&
      near(line[nrow(line), ], sd$snap_lon[k], sd$snap_lat[k])
  }, logical(1))
}

# The files of detailed_itineraries(output_dir = ) of peabiru and r5r: the
# same file names and header lines, and the rows read as text identical but
# for the walk off the street, as expect_itineraries_r5r() checks it (the
# numbers it compares are read as numbers; every other column must be the
# same text).
expect_itinerary_files_r5r <- function(dir_pb, dir_r5, network, street_mode, ...) {
  files <- list.files(dir_r5)
  # peabiru writes no file for a pair whose only trip the walk at the
  # destination takes beyond the limit (checked as for the rows below);
  # a file r5r does not write is a pair whose only trip is peabiru's faster
  # direct trip, by car or along one street segment (checked as for the
  # rows below)
  extra <- setdiff(list.files(dir_pb), files)
  num <- c("from_lat", "from_lon", "to_lat", "to_lon", "total_duration", "total_distance",
           "segment_duration", "distance")
  int <- c("option", "segment")
  read <- function(path) {
    x <- utils::read.csv(path, colClasses = "character", check.names = FALSE)
    for (col in intersect(num, names(x))) x[[col]] <- as.numeric(x[[col]])
    for (col in intersect(int, names(x))) x[[col]] <- as.integer(x[[col]])
    x
  }
  for (f in extra) {
    x <- read(file.path(dir_pb, f))
    expect_itineraries_r5r(x, x[0, ], network, street_mode, ...)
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
# `files = TRUE` compares two output_dir directories instead. `r5r_network`:
# see expect_itineraries_r5r().
itineraries_match_r5r <- function(pb, r5, network, args, files = FALSE, r5r_network = NULL) {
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
      expect_itinerary_files_r5r(pb, r5, network, street, walk_speed = walk, limit = limit,
                                 args = args, r5r_network = r5r_network)
    } else {
      expect_itineraries_r5r(pb, r5, network, street, walk_speed = walk, limit = limit,
                             args = args, r5r_network = r5r_network)
    }
    TRUE
  }, error = function(e) {
    message(conditionMessage(e))
    FALSE
  })
}
