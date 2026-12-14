# Parity with r5r on networks built with an elevation raster: r5r's Porto
# Alegre sample with its poa_elevation.tif, and the Sao Paulo fixture with
# the synthetic spo_hills.tif, also warped by GDAL to SIRGAS 2000 /
# UTM zone 23S (spo_hills_31983.tif, 50 m, bilinear) and to SIRGAS 2000
# longitude and latitude (spo_hills_4674.tif, Float32), which r5r reads
# through GeoTools' coordinate transforms; and spo_voids.tif, spo_hills.tif
# with voids of -32768 and patches of -9999, which r5r stores wrapped
# around as 16-bit decimetres. Needs r5r, a JDK 21 and the R5 jar (see
# helper-r5r.R). The rasters are those of the package's tests
# (r/tests/testthat/fixtures). bench/compare/elevation_parity.R runs the
# full comparison.

elevation_networks <- local({
  nets <- list()
  function(key) {
    if (!is.null(nets[[key]])) return(nets[[key]])
    city <- sub("-.*", "", key)
    model <- toupper(sub(".*-", "", key))
    dir <- file.path(tempdir(), paste0("peabiru-parity-elev-", key))
    unlink(dir, recursive = TRUE)
    dir.create(dir)
    if (city == "poa") {
      src <- r5r_sample("poa", packages = "sf") # helper-r5r.R
      file.copy(file.path(src, c("poa_osm.pbf", "poa_eptc.zip", "poa_trensurb.zip",
                                 "poa_elevation.tif")), dir)
      points <- read.csv(file.path(src, "poa_hexgrid.csv"), colClasses = c(id = "character"))
      points <- points[seq(1, nrow(points), by = 9), ]
    } else {
      r5r_sample("spo", packages = "sf")
      file.copy(file.path(fixture_path(), c("spo_osm.pbf", "spo_gtfs.zip")), dir)
      tif <- switch(city, spo = "spo_hills.tif", spovoids = "spo_voids.tif",
                    paste0("spo_hills_", sub("spo", "", city), ".tif"))
      file.copy(package_fixture(tif), dir)
      points <- fixture_points()
    }
    if (is.null(getOption("java.parameters"))) options(java.parameters = "-Xmx2G")
    why <- NULL
    r5 <- tryCatch(suppressMessages(r5r::build_network(dir, elevation = model)),
                   error = function(e) {
                     why <<- conditionMessage(e)
                     NULL
                   })
    skip_without_r5r(is.null(r5), paste0("r5r could not build a network: ", why))
    # (spo_voids.tif warns about its wrapped values; r5r says nothing)
    if (city == "spovoids") {
      expect_warning(pb <- build_network(dir, elevation = model, n_threads = 2),
                     "wrapped around")
    } else {
      pb <- build_network(dir, elevation = model, n_threads = 2)
    }
    nets[[key]] <<- list(r5 = r5, pb = pb, points = points)
    nets[[key]]
  }
})

# Identical, but for travel times by bicycle below max_lts = 4, which walk
# the parts of the end segments a cyclist may not ride
# (expect_bicycle_times_r5r() in helper-r5r.R; a part of a segment has no
# slope cost in either package).
expect_elevation_parity <- function(key, fun, ...) {
  n <- elevation_networks(key)
  local_output("data.table")
  pb <- getExportedValue("peabiru", fun)(n$pb, ..., n_threads = 2)
  r5 <- getExportedValue("r5r", fun)(n$r5, ..., n_threads = 2, progress = FALSE)
  a <- list(...)
  expect_r5r_by_mode(pb, r5, a$mode, a$mode_egress,
                     limit = if (is.null(a$max_trip_duration)) 120 else a$max_trip_duration,
                     network = n$pb, args = a)
}

test_that("walking and cycling with elevation equal r5r's", {
  for (key in c("poa-tobler", "poa-minetti", "spo-tobler", "spo31983-tobler",
                 "spo4674-minetti")) {
    pts <- elevation_networks(key)$points
    expect_identical(elevation_networks(key)$pb$elevation, toupper(sub(".*-", "", key)))
    expect_elevation_parity(key, "travel_time_matrix", origins = pts, destinations = pts,
                            mode = "WALK")
    expect_elevation_parity(key, "travel_time_matrix", origins = pts,
                            destinations = pts[1:20, ], mode = "WALK", walk_speed = 4.4)
    expect_elevation_parity(key, "travel_time_matrix", origins = pts, destinations = pts,
                            mode = "BICYCLE", bike_speed = 15, max_lts = 3)
    expect_elevation_parity(key, "travel_time_matrix", origins = pts, destinations = pts,
                            mode = "BICYCLE", bike_speed = 15, max_lts = 4)
  }
})

test_that("transit access and accessibility with elevation equal r5r's", {
  key <- "poa-tobler"
  pts <- elevation_networks(key)$points
  pts$jobs <- seq_len(nrow(pts))
  expect_elevation_parity(key, "travel_time_matrix", origins = pts, destinations = pts,
                          mode = c("BICYCLE", "TRANSIT"), max_bike_time = 20L,
                          departure_datetime = departure, seed = 1L)
  expect_elevation_parity(key, "accessibility", origins = pts, destinations = pts,
                          opportunities_colnames = "jobs", mode = c("WALK", "TRANSIT"),
                          cutoffs = c(20L, 40L), departure_datetime = departure, seed = 1L)
})

test_that("a scenario on a network with elevation equals r5r's, with a warning", {
  key <- "spo-tobler"
  n <- elevation_networks(key)
  pts <- n$points
  local_output("data.table")
  expect_warning(
    pb <- travel_time_matrix(n$pb, pts, pts, mode = "WALK", carspeed_scale = 0.9,
                             n_threads = 2),
    "without the slope costs"
  )
  r5 <- suppressMessages(suppressWarnings(
    r5r::travel_time_matrix(n$r5, pts, pts, mode = "WALK", carspeed_scale = 0.9,
                            n_threads = 2, progress = FALSE)
  ))
  expect_identical_r5r(pb, r5)
})

test_that("rasters in SIRGAS 2000 give r5r's transit times and itineraries", {
  for (key in c("spo31983-tobler", "spo4674-minetti")) {
    n <- elevation_networks(key)
    pts <- n$points
    expect_elevation_parity(key, "travel_time_matrix", origins = pts, destinations = pts,
                            mode = c("BICYCLE", "TRANSIT"), max_bike_time = 20L,
                            departure_datetime = departure, seed = 1L)
    # r5r's but for the walk off the street at the destination (helper-r5r.R)
    local_output("data.table")
    args <- list(origins = pts[1:8, ], destinations = pts[9:16, ], mode = "BICYCLE",
                 departure_datetime = departure, drop_geometry = TRUE, n_threads = 2)
    pb <- do.call(detailed_itineraries, c(list(n$pb), args))
    r5 <- do.call(r5r::detailed_itineraries, c(list(n$r5), args, progress = FALSE))
    expect_itineraries_r5r(pb, r5, n$pb, "BICYCLE")
  }
})

test_that("voids and values beyond +/-3276.7 m wrap around as in r5r", {
  key <- "spovoids-tobler"
  pts <- elevation_networks(key)$points
  for (mode in c("WALK", "BICYCLE")) {
    expect_elevation_parity(key, "travel_time_matrix", origins = pts, destinations = pts,
                            mode = mode)
  }
})
