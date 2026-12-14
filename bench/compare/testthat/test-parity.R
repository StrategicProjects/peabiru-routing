# Parity with r5r on its own sample data (Sao Paulo: OSM extract and the
# SPTrans frequency-based GTFS). Needs r5r, a JDK 21 and the R5 jar (see
# helper-r5r.R). bench/compare/r_parity.R runs the full comparison on both
# sample cities.

r5r_network <- local({
  net <- NULL
  function() {
    if (!is.null(net)) return(net)
    src <- r5r_sample("spo", packages = "sf") # helper-r5r.R
    dir <- file.path(tempdir(), "peabiru-parity-spo")
    unlink(dir, recursive = TRUE)
    dir.create(dir)
    file.copy(file.path(src, c("spo_osm.pbf", "spo.zip")), dir)
    r5 <- r5r_network_or_skip(dir)
    pb <- build_network(dir, n_threads = 2)
    points <- read.csv(file.path(src, "spo_hexgrid.csv"), colClasses = c(id = "character"))
    net <<- list(r5 = r5, pb = pb, points = points)
    net
  }
})

# Identical, but for travel times that involve a car, which count the turn
# onto the destination's street segment in peabiru (expect_car_times_r5r()
# in helper-r5r.R), and those by bicycle below max_lts = 4, which walk the
# parts of the end segments a cyclist may not ride (expect_bicycle_times_r5r()).
expect_same_as_r5r <- function(fun, ...) {
  n <- r5r_network()
  local_output("data.table")
  pb <- getExportedValue("peabiru", fun)(n$pb, ..., n_threads = 2)
  r5 <- getExportedValue("r5r", fun)(n$r5, ..., n_threads = 2, progress = FALSE)
  a <- list(...)
  limit <- if (is.null(a$max_trip_duration)) 120 else a$max_trip_duration
  car_limit <- if (any(c("TRANSIT", "BUS", "RAIL", "SUBWAY") %in% toupper(a$mode))) a$max_car_time
  if (is.null(car_limit) && !is.null(a$max_car_time)) limit <- min(limit, a$max_car_time)
  expect_r5r_by_mode(pb, r5, a$mode, a$mode_egress, limit, car_limit, network = n$pb, args = a)
}

test_that("street travel time matrices equal r5r's (by car and bicycle, in their relations)", {
  pts <- r5r_network()$points[1:80, ]
  for (m in c("WALK", "BICYCLE", "CAR")) {
    expect_same_as_r5r("travel_time_matrix", origins = pts, destinations = pts,
                       mode = m, departure_datetime = departure)
  }
  # every part of a street a cyclist may ride: identical
  expect_same_as_r5r("travel_time_matrix", origins = pts, destinations = pts,
                     mode = "BICYCLE", max_lts = 4L, departure_datetime = departure)
  # r5r swaps origins and destinations for WALK
  expect_same_as_r5r("travel_time_matrix", origins = pts, destinations = pts[1:10, ],
                     mode = "WALK", departure_datetime = departure)
})

test_that("transit travel time matrices equal r5r's", {
  pts <- r5r_network()$points[1:80, ]
  expect_same_as_r5r("travel_time_matrix", origins = pts, destinations = pts,
                     mode = c("WALK", "TRANSIT"), departure_datetime = departure,
                     percentiles = c(5, 25, 50, 75, 95), seed = 42)
  expect_same_as_r5r("travel_time_matrix", origins = pts, destinations = pts,
                     mode = c("WALK", "TRANSIT"), departure_datetime = departure,
                     time_window = 1, max_walk_time = 15, seed = 42)
})

test_that("accessibility equals r5r's, bit for bit (by bicycle, at most r5r's)", {
  pts <- r5r_network()$points
  o <- pts[1:40, ]
  expect_same_as_r5r("accessibility", origins = o, destinations = pts,
                     opportunities_colnames = c("jobs", "schools"),
                     mode = c("WALK", "TRANSIT"), departure_datetime = departure,
                     cutoffs = c(20, 40), percentiles = c(5, 50), seed = 42)
  expect_same_as_r5r("accessibility", origins = o, destinations = pts,
                     opportunities_colnames = "jobs",
                     mode = c("WALK", "TRANSIT"), departure_datetime = departure,
                     decay_function = "logistic", decay_value = 8,
                     cutoffs = c(20, 40), max_trip_duration = 60, seed = 42)
  expect_same_as_r5r("accessibility", origins = o, destinations = pts,
                     opportunities_colnames = "jobs", mode = "BICYCLE",
                     decay_function = "fixed_exponential", decay_value = 0.002)
  expect_same_as_r5r("accessibility", origins = o, destinations = pts,
                     opportunities_colnames = "jobs", mode = "BICYCLE", max_lts = 4L,
                     decay_function = "fixed_exponential", decay_value = 0.002)
})

test_that("expanded and arrival matrices equal r5r's", {
  pts <- r5r_network()$points
  expect_same_as_r5r("expanded_travel_time_matrix", origins = pts[1:5, ],
                     destinations = pts, mode = c("WALK", "TRANSIT"),
                     departure_datetime = departure, time_window = 3,
                     breakdown = TRUE, seed = 42)
  expect_same_as_r5r("arrival_travel_time_matrix", origins = pts[1:5, ],
                     destinations = pts, mode = c("WALK", "TRANSIT"),
                     arrival_datetime = departure + 3600, max_trip_duration = 45,
                     seed = 42)
})

# Identical, class and geometry included (the same polygons go through
# sf::st_make_valid()): an sf data.table for polygons, a plain sf for lines.
# By car, lines are compared by their times (see below); polygons by car
# are not compared here.
expect_same_isochrone <- function(...) {
  skip_if_not_installed("sf")
  n <- r5r_network()
  local_output("data.table")
  # r5r keeps sf's spherical repair of the polygons, whatever s2 does to
  # their area
  local_isochrone_repair("spherical")
  pb <- isochrone(n$pb, ..., n_threads = 2)
  r5 <- r5r::isochrone(n$r5, ..., n_threads = 2, progress = FALSE)
  a <- list(...)
  if (identical(toupper(a$mode), "CAR") && isFALSE(a$polygon_output)) {
    # by car, the time of each edge counts the turn onto it (the difference
    # car-turn-at-destination): the same class and columns, each edge's
    # time in the relation of expect_car_times_r5r(), and an edge in one
    # table only within a minute of the largest cutoff in the other; edges
    # are listed from a time of 1 minute, so an edge r5r reaches in 0
    # minutes (left out) may be in peabiru's in 1 or 2
    expect_identical(class(pb), class(r5))
    k <- function(x) paste(x$id, x$edge_index)
    low <- !k(pb) %in% k(r5) & pb$travel_time_p50 <= 2
    expect_car_times_r5r(pb[!low, ], r5, limit = max(a$cutoffs))
    return(invisible())
  }
  expect_identical_r5r(pb, r5)
}

test_that("isochrones equal r5r's", {
  # isoband's ring order is that of the C++ library it was built with
  # (libc++ on macOS, libstdc++ on Linux and Windows); the core follows the
  # platform's
  o <- r5r_network()$points[c(1, 50, 120), ]
  expect_same_isochrone(origins = o, mode = "WALK", cutoffs = c(0, 10, 20),
                        departure_datetime = departure)
  expect_same_isochrone(origins = o, mode = "TRANSIT", cutoffs = c(0, 15, 30),
                        departure_datetime = departure, percentiles = c(25, 50),
                        seed = 42)
  expect_same_isochrone(origins = o, mode = "CAR", cutoffs = c(0, 5, 10),
                        departure_datetime = departure, polygon_output = FALSE)
  expect_same_isochrone(origins = o, mode = "TRANSIT", cutoffs = c(0, 15, 30),
                        departure_datetime = departure, polygon_output = FALSE,
                        seed = 42)
})

test_that("scenarios equal r5r's", {
  skip_if_not_installed("sf")
  local_output("data.table")
  n <- r5r_network()
  pts <- n$points[1:80, ]
  edges <- street_network_to_sf(n$pb)$edges
  ways <- unique(edges$osm_id)
  set.seed(3)
  osm <- data.frame(osm_id = sample(ways, 300), max_speed = sample(c(0, 0.4, 1.7), 300, TRUE),
                    speed_type = "scale")
  kmh <- data.frame(osm_id = sample(ways, 300), max_speed = runif(300, 5, 80),
                    speed_type = "km/h")
  lts <- data.frame(osm_id = sample(ways, 300), lts = sample(1:4, 300, TRUE))
  box <- sf::st_bbox(sf::st_as_sf(pts[1:40, ], coords = c("lon", "lat"), crs = 4326))
  poly <- sf::st_sf(poly_id = "a", scale = 0.6, priority = 1L, geometry = sf::st_as_sfc(box))
  lines <- sf::st_sf(line_id = as.character(1:200), lts = sample(1:4, 200, TRUE),
                     priority = 1L, geometry = sf::st_geometry(edges)[1:200])
  for (s in list(list(mode = "CAR", new_carspeeds = osm, carspeed_scale = 0.8),
                 list(mode = "CAR", new_carspeeds = kmh),
                 list(mode = "CAR", new_carspeeds = poly, carspeed_scale = 1.2),
                 list(mode = "BICYCLE", new_lts = lts),
                 list(mode = "BICYCLE", new_lts = lines, max_lts = 3),
                 list(mode = c("BICYCLE", "TRANSIT"), new_lts = lts, seed = 42,
                      max_bike_time = 20),
                 list(mode = c("CAR", "TRANSIT"), carspeed_scale = 0.5, seed = 42,
                      max_car_time = 15))) {
    suppressWarnings(do.call(expect_same_as_r5r,
                             c(list("travel_time_matrix", origins = pts, destinations = pts,
                                    departure_datetime = departure), s)))
  }
  # detailed itineraries on the scenario's network: osm_link_ids and
  # output_dir with the geometry
  set.seed(4)
  o <- pts[sample(nrow(pts), 30), ]
  d <- pts[sample(nrow(pts), 30), ]
  for (s in list(list(mode = "CAR", new_carspeeds = osm, carspeed_scale = 0.8, osm_link_ids = TRUE),
                 list(mode = "BICYCLE", new_lts = lines, osm_link_ids = TRUE))) {
    args <- c(list(origins = o, destinations = d, departure_datetime = departure), s)
    pb <- suppressWarnings(do.call(detailed_itineraries, c(list(n$pb), args, n_threads = 2)))
    r5 <- suppressWarnings(do.call(r5r::detailed_itineraries,
                                   c(list(n$r5), args, n_threads = 2, progress = FALSE)))
    # r5r's but for the walk off the street at the destination and the
    # car's fastest route (helper-r5r.R)
    expect_itineraries_r5r(pb, r5, n$pb, s$mode, args = args, r5r_network = n$r5)
  }
  dirs <- c(tempfile(), tempfile())
  for (x in dirs) dir.create(x)
  args <- list(origins = o, destinations = d, mode = "CAR", new_carspeeds = kmh,
               departure_datetime = departure)
  suppressWarnings(do.call(detailed_itineraries, c(list(n$pb), args, output_dir = dirs[1])))
  suppressWarnings(do.call(r5r::detailed_itineraries,
                           c(list(n$r5), args, output_dir = dirs[2], progress = FALSE)))
  expect_itinerary_files_r5r(dirs[1], dirs[2], n$pb, "CAR", args = args, r5r_network = n$r5)
})

# Identical, the sf data.table's class and the geometry included, but for
# the walk off the street at the end of a direct trip, which peabiru counts
# at both ends (r5r at the origin only), and for the direct car trips,
# which take the fastest route in peabiru (never slower than r5r's, the
# same where r5r's route is the fastest, and within the travel-time matrix
# of both packages): expect_itineraries_r5r() in helper-r5r.R checks the
# relation of those durations and distances to r5r's.
# bench/compare/itinerary_parity.R covers public transport (Porto Alegre).
test_that("detailed itineraries equal r5r's", {
  skip_if_not_installed("sf")
  local_output("data.table")
  n <- r5r_network()
  pts <- n$points
  set.seed(7)
  o <- pts[sample(nrow(pts), 60), ]
  d <- pts[sample(nrow(pts), 60), ]
  d[1:3, ] <- o[1:3, ]
  for (a in list(list(mode = "WALK"), list(mode = "BICYCLE", max_lts = 4),
                 list(mode = "CAR", drop_geometry = TRUE),
                 list(mode = "WALK", walk_speed = 5, max_walk_time = 20),
                 list(mode = "CAR", osm_link_ids = TRUE),
                 list(mode = "BICYCLE", osm_link_ids = TRUE))) {
    args <- c(list(origins = o, destinations = d, departure_datetime = departure), a)
    pb <- do.call(detailed_itineraries, c(list(n$pb), args, n_threads = 2))
    r5 <- do.call(r5r::detailed_itineraries, c(list(n$r5), args, n_threads = 2, progress = FALSE))
    walk <- if (is.null(a$walk_speed)) 3.6 else a$walk_speed
    expect_itineraries_r5r(pb, r5, n$pb, a$mode, walk_speed = walk,
                           limit = min(a$max_walk_time, 120), args = args,
                           r5r_network = n$r5)
  }
  # output_dir: the same files and lines, with the geometry
  dirs <- c(tempfile(), tempfile())
  for (x in dirs) dir.create(x)
  args <- list(origins = o[1:20, ], destinations = d[1:20, ], mode = "BICYCLE",
               departure_datetime = departure)
  do.call(detailed_itineraries, c(list(n$pb), args, output_dir = dirs[1]))
  do.call(r5r::detailed_itineraries, c(list(n$r5), args, output_dir = dirs[2], progress = FALSE))
  expect_itinerary_files_r5r(dirs[1], dirs[2], n$pb, "BICYCLE")
  # a deliberate difference: r5r refuses public transport on a
  # frequency-based GTFS; peabiru routes it with expected waits and says so
  tr <- list(origins = o[1, ], destinations = d[1, ], mode = c("WALK", "TRANSIT"),
             departure_datetime = departure)
  expect_error(suppressMessages(do.call(r5r::detailed_itineraries, c(list(n$r5), tr))), "frequencies")
  expect_message(it <- do.call(detailed_itineraries, c(list(n$pb), tr, drop_geometry = TRUE)),
                 class = "peabiru_expected_wait")
  expect_true("expected_wait" %in% names(it))
})

# ---- fares ------------------------------------------------------------------

test_that("fare structures equal r5r's, and each reads the other's files", {
  n <- r5r_network()
  local_output("data.table")
  for (by in c("MODE", "AGENCY_ID", "AGENCY_NAME", "GENERIC")) {
    pb <- setup_fare_structure(n$pb, 4.8, by = by)
    r5 <- r5r::setup_fare_structure(n$r5, 4.8, by = by)
    expect_identical_r5r(pb, r5)
  }
  # read_fare_structure() of r5r's file, an empty table included
  fs <- r5r::setup_fare_structure(n$r5, 4.8, by = "GENERIC")
  fs$fares_per_transfer <- utils::head(fs$fares_per_transfer, 0)
  z <- tempfile(fileext = ".zip")
  r5r::write_fare_structure(fs, z)
  expect_identical_r5r(read_fare_structure(z), r5r::read_fare_structure(z))
  fs <- r5r::setup_fare_structure(n$r5, 3.75)
  zr <- tempfile(fileext = ".zip")
  r5r::write_fare_structure(fs, zr)
  lr <- utils::unzip(zr, list = TRUE)
  er <- tempfile()
  utils::unzip(zr, exdir = er)
  # a structure read in any class writes r5r's files
  for (kind in c("data.table", "tibble", "data.frame")) {
    local_output(kind)
    zp <- tempfile(fileext = ".zip")
    write_fare_structure(read_fare_structure(zr), zp)
    a <- r5r::read_fare_structure(zp)
    b <- r5r::read_fare_structure(zr)
    expect_identical_r5r(a, b)
    # the same entries in the same order, deflated, with the same contents
    lp <- utils::unzip(zp, list = TRUE)
    expect_identical(lp[, 1:2], lr[, 1:2])
    expect_lt(file.size(zp), sum(lp$Length))
    ep <- tempfile()
    utils::unzip(zp, exdir = ep)
    for (f in lr$Name) {
      expect_identical(readBin(file.path(ep, f), "raw", 1e7), readBin(file.path(er, f), "raw", 1e7))
    }
  }
})

# Porto Alegre (r5r's sample: timetables only, two feeds), for the fares.
r5r_poa_network <- local({
  net <- NULL
  function() {
    if (!is.null(net)) return(net)
    src <- r5r_sample("poa", packages = "sf") # helper-r5r.R
    dir <- file.path(tempdir(), "peabiru-parity-poa")
    unlink(dir, recursive = TRUE)
    dir.create(dir)
    file.copy(file.path(src, c("poa_osm.pbf", "poa_eptc.zip", "poa_trensurb.zip")), dir)
    r5 <- r5r_network_or_skip(dir)
    pb <- build_network(dir, n_threads = 2)
    points <- read.csv(file.path(src, "poa_hexgrid.csv"), colClasses = c(id = "character"))
    net <<- list(r5 = r5, pb = pb, points = points)
    net
  }
})

# Fares are compared on timetables: on frequency-based trips the two
# packages differ on purpose (below).
test_that("travel times with fares and the Pareto frontier equal r5r's", {
  n <- r5r_poa_network()
  local_output("data.table")
  set.seed(3)
  pts <- n$points[sample(nrow(n$points), 40), ]
  fs <- r5r::setup_fare_structure(n$r5, 4.8)
  fs$fares_per_transfer$fare <- 7.2
  both <- function(fun, ...) {
    pb <- getExportedValue("peabiru", fun)(n$pb, ..., n_threads = 2)
    r5 <- getExportedValue("r5r", fun)(n$r5, ..., n_threads = 2, progress = FALSE)
    expect_identical_r5r(pb, r5)
  }
  both("travel_time_matrix", origins = pts, destinations = pts,
       mode = c("WALK", "TRANSIT"), departure_datetime = departure,
       fare_structure = fs, max_fare = 7.2, draws_per_minute = 2, seed = 42)
  both("pareto_frontier", origins = pts[1:10, ], destinations = pts,
       mode = c("WALK", "TRANSIT"), departure_datetime = departure,
       fare_structure = fs, fare_cutoffs = c(0, 4.8, 7.2, 9.6), seed = 42)
})

# A deliberate difference: with a fare structure r5r rides a frequency-based
# trip only in the last period it has in the day (on this sample at 14:00 its
# times with fares are the walking times); peabiru rides it in every period,
# and its times with fares that never bind are those without fares up to
# the sampling of the departures.
test_that("with fares, frequency-based trips are ridden where r5r walks", {
  n <- r5r_network()
  local_output("data.frame")
  pts <- n$points[1:40, ]
  fs <- r5r::setup_fare_structure(n$r5, 4.4)
  args <- list(origins = pts, destinations = pts, departure_datetime = departure,
               seed = 42, n_threads = 2)
  times <- function(m) {
    m <- as.data.frame(m)
    stats::setNames(m$travel_time_p50, paste(m$from_id, m$to_id))
  }
  transit <- c("WALK", "TRANSIT")
  r5_walk <- times(do.call(r5r::travel_time_matrix,
                           c(list(n$r5, mode = "WALK", progress = FALSE), args)))
  r5_fares <- times(do.call(r5r::travel_time_matrix,
                            c(list(n$r5, mode = transit, fare_structure = fs,
                                   progress = FALSE), args)))
  expect_identical(r5_fares[order(names(r5_fares))], r5_walk[order(names(r5_walk))])
  pb_walk <- times(do.call(travel_time_matrix, c(list(n$pb, mode = "WALK"), args)))
  expect_identical(pb_walk[order(names(pb_walk))], r5_walk[order(names(r5_walk))])
  pb_fares <- times(do.call(travel_time_matrix,
                            c(list(n$pb, mode = transit, fare_structure = fs), args)))
  pb_plain <- times(do.call(travel_time_matrix, c(list(n$pb, mode = transit), args)))
  expect_setequal(names(pb_fares), names(pb_plain))
  k <- intersect(names(pb_fares), names(pb_walk))
  expect_true(all(pb_fares[k] <= pb_walk[k]))
  # 46 of the 1600 pairs on this machine
  expect_gt(sum(pb_fares[k] < pb_walk[k]), 20)
  expect_lt(stats::median(abs(pb_fares - pb_plain[names(pb_fares)])), 2)
})
