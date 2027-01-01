# build_network(road_features, surface_speeds) and `avoid`. The ways are the
# core's, tested there; these check the R layer, and that the tables are those
# of the command line: the files river_*.csv and river_directions.jsonl are
# what it writes (the test road_features_the_packages_compare_with of
# crates/peabiru-cli keeps them so, here and in the other packages) for
# river_osm.pbf, which tools/river_sample.py makes.

river_path <- local({
  path <- NULL
  function() {
    if (is.null(path)) {
      path <<- tempfile("peabiru-river-")
      dir.create(path)
      file.copy(test_path("fixtures", "river_osm.pbf"), path)
    }
    path
  }
})
river <- function(..., road_features = TRUE) {
  build_network(river_path(), n_threads = 2, road_features = road_features, ...)
}
river_network <- local({
  network <- NULL
  function() {
    if (is.null(network)) network <<- river(street_names = TRUE)
    network
  }
})
river_points <- function() read.csv(test_path("fixtures", "river_points.csv"))
all_three <- c("toll", "ferry", "unpaved")
road <- c("toll_distance", "ferry_distance", "unpaved_distance", "not_avoided")

steps <- function(..., network = river_network()) {
  driving_directions(network, river_points(), river_points(), all_to_all = TRUE,
                     ..., n_threads = 2)
}
trips <- function(..., network = river_network(), mode = "CAR") {
  detailed_itineraries(network, river_points(), river_points(), all_to_all = TRUE, mode = mode,
                       departure_datetime = departure, drop_geometry = TRUE,
                       ..., n_threads = 2)
}
# a table of the command line, with the types of `like`: what is empty is
# missing, but for the two columns that are never so
written <- function(name, like) {
  want <- read.csv(test_path("fixtures", name), na.strings = "", encoding = "UTF-8")
  for (column in intersect(c("not_avoided", "route"), names(want))) {
    want[[column]] <- as.character(want[[column]])
    want[[column]][is.na(want[[column]])] <- ""
  }
  for (column in names(like)) storage.mode(want[[column]]) <- typeof(like[[column]])
  want[names(like)]
}

test_that("the directions are those of the command line", {
  local_output("data.frame")
  x <- steps(avoid = all_three, drop_geometry = TRUE)
  expect_identical(names(x)[17:21], c("lat", road))
  expect_identical(vapply(x[road], typeof, "", USE.NAMES = FALSE),
                   c("integer", "integer", "integer", "character"))
  expect_identical(x, written("river_directions.csv", x))
  osrm <- steps(avoid = "toll", format = "osrm")
  lines <- readLines(test_path("fixtures", "river_directions.jsonl"), encoding = "UTF-8")
  expect_identical(enc2utf8(paste0("{\"from_id\":\"", osrm$from_id, "\",\"to_id\":\"", osrm$to_id,
                                   "\",\"osrm\":", osrm$osrm, "}")), lines)
  # the order and repeats do not matter, and nothing is nothing
  expect_identical(steps(avoid = rev(c(all_three, "toll")), drop_geometry = TRUE), x)
  expect_identical(steps(avoid = character(), drop_geometry = TRUE), steps(drop_geometry = TRUE))
  skip_if_not_installed("sf")
  lines <- steps(avoid = all_three)
  expect_identical(names(lines), c(names(x), "geometry"))
  expect_identical(sf::st_drop_geometry(lines), x)
  none <- driving_directions(river_network(), river_points()[1, ],
                             data.frame(id = "far", lon = -33, lat = -8))
  expect_identical(names(none), names(lines))
  expect_identical(nrow(none), 0L)
})

test_that("the itineraries are those of the command line", {
  local_output("data.frame")
  x <- trips(avoid = all_three, max_car_time = 13)
  expect_identical(names(x)[16:20], c("route", road))
  expect_identical(x, written("river_itineraries.csv", x))
  expect_setequal(x$not_avoided, c("", "toll", "toll;ferry"))
  slower <- trips(network = river(surface_speeds = c(gravel = 0.5, rough_paved = 0.4)))
  expect_identical(slower, written("river_itineraries_slower.csv", slower))
  # the ids come after
  skip_if_not_installed("sf")
  more <- detailed_itineraries(river_network(), river_points()[1, ], river_points()[2, ],
                               mode = "CAR", osm_link_ids = TRUE, ride_details = TRUE)
  expect_identical(names(more)[16:21], c("route", road, "trip_id"))
})

test_that("trips that are not by car have no such metres", {
  local_output("data.frame")
  walks <- trips(mode = "WALK")
  expect_gt(nrow(walks), 0)
  expect_identical(vapply(walks[road], typeof, "", USE.NAMES = FALSE),
                   c("integer", "integer", "integer", "character"))
  expect_true(all(is.na(walks[road[1:3]])))
  expect_true(all(walks$not_avoided == ""))
})

test_that("the files of output_dir have the columns", {
  dir <- tempfile("peabiru-road-")
  dir.create(dir)
  on.exit(unlink(dir, recursive = TRUE), add = TRUE)
  trips(avoid = "toll", output_dir = dir)
  one <- read.csv(file.path(dir, "from_west_to_east.csv"))
  expect_identical(names(one)[16:20], c("route", road))
  expect_gt(one$unpaved_distance, 2000)
})

test_that("the trace matched to the streets has the metres too", {
  local_output("data.frame")
  over <- data.frame(lon = -34 + c(6.5, 8, 10, 12, 14, 16, 17.5) * 0.002, lat = -7.992)
  x <- match_trace(river_network(), over, output = "directions", drop_geometry = TRUE, n_threads = 2)
  expect_identical(names(x)[18:21], road)
  expect_gt(sum(x$toll_distance), 2000)
  expect_true(all(x$not_avoided == ""))
})

test_that("street_edges has the surface and the marks", {
  local_output("data.frame")
  want <- read.csv(test_path("fixtures", "river_street_edges.csv"), na.strings = "",
                   encoding = "UTF-8")
  x <- street_edges(river_network(), want$edge_id)
  added <- c("surface", all_three)
  expect_identical(names(x)[12:16], c("length_m", added))
  expect_identical(vapply(x[added], typeof, "", USE.NAMES = FALSE),
                   c("character", "logical", "logical", "logical"))
  for (column in names(x)) {
    if (is.logical(x[[column]])) want[[column]] <- want[[column]] == "true"
    storage.mode(want[[column]]) <- typeof(x[[column]])
  }
  expect_identical(x, want)
  of <- function(name) as.list(x[which(x$name == name), added])
  expect_identical(unname(of("River Bridge")), list("paved", TRUE, FALSE, FALSE))
  expect_identical(unname(of("River Ferry")), list(NA_character_, FALSE, TRUE, FALSE))
  # taken for unpaved, with nothing said of its surface
  expect_identical(unname(of("Farm Lane")), list(NA_character_, FALSE, FALSE, TRUE))
  # no edge, and the columns all the same
  none <- street_edges(river_network(), integer())
  expect_identical(vapply(none, typeof, ""), vapply(x, typeof, ""))
  # they do not need the names
  expect_warning(unnamed <- street_edges(river(), want$edge_id), "without street names")
  expect_identical(unnamed[added], x[added])
  # and are not there on a network without road features
  some <- c(0, 14, 28, 392, 394)
  plain <- street_edges(river(road_features = FALSE, street_names = TRUE), some)
  expect_identical(plain, street_edges(river_network(), some)[names(x)[1:12]])
})

test_that("a network without road features gives the tables it gave", {
  local_output("data.frame")
  plain <- river(street_names = TRUE, road_features = FALSE)
  expect_false(any(road %in% names(steps(network = plain, drop_geometry = TRUE))))
  expect_false(any(road %in% names(trips(network = plain))))
  expect_no_match(steps(network = plain, format = "osrm")$osrm, "classes")
  expect_error(steps(network = plain, avoid = "toll"), "build_network\\(road_features = TRUE\\)")
  expect_error(trips(network = plain, avoid = "toll"), "build_network\\(road_features = TRUE\\)")
  # nothing to avoid is no error
  expect_identical(steps(network = plain, avoid = NULL, drop_geometry = TRUE),
                   steps(network = plain, drop_geometry = TRUE))
})

test_that("avoid is checked", {
  for (call in list(steps, trips)) {
    expect_error(call(avoid = "sand"),
                 "'avoid' must be \"toll\", \"ferry\" or \"unpaved\", not \"sand\"")
    expect_error(call(avoid = NA_character_), "avoid")
    expect_error(call(avoid = TRUE), "avoid")
  }
  for (mode in c("WALK", "BICYCLE")) {
    expect_error(trips(mode = mode, avoid = "toll"), "mode = \"CAR\" alone")
  }
  expect_error(
    suppressMessages(detailed_itineraries(
      fixture_network(), fixture_points()[1, ], fixture_points()[2, ], mode = c("CAR", "TRANSIT"),
      departure_datetime = departure, avoid = "toll", drop_geometry = TRUE
    )),
    "mode = \"CAR\" alone"
  )
})

test_that("surface_speeds is checked", {
  expect_identical(assign_surface_speeds(list(gravel = 0.5, bad = 3L)), c(gravel = 0.5, bad = 3))
  bad <- list(
    list(NA, "surface_speeds"), list("yes", "Must be TRUE, FALSE or a named numeric vector"),
    list(0.5, "Must be TRUE, FALSE or a named"), list(numeric(), "Must be TRUE, FALSE or a named"),
    list(c(stone = 0.5), "no value named \"stone\": the names are paved, rough_paved"),
    list(c(gravel = 5), "gravel must be a factor above 0 and up to 1, not 5"),
    list(c(gravel = NA_real_), "gravel must be a factor"),
    list(c(earth = 0), "earth must be a factor"), list(c(bad = 0), "bad must be a speed above 0"),
    list(c(bad = 3, bad = 4), "\"bad\" more than once"), list(NULL, "surface_speeds"),
    # a list has the same values, and R would make numbers of these
    list(list(gravel = 0.5, bad = TRUE), "Must be TRUE, FALSE or a named numeric vector"),
    list(list(gravel = 0.5, bad = factor("a")), "Must be TRUE, FALSE or a named numeric"),
    list(list(gravel = 0.5, bad = "3"), "Must be TRUE, FALSE or a named numeric vector"),
    list(list(gravel = 5), "gravel must be a factor above 0 and up to 1, not 5")
  )
  for (case in bad) {
    expect_error(river(surface_speeds = case[[1]]), case[[2]])
  }
  expect_error(river(road_features = NA), "road_features")
  # as a list, and with a limit taken away
  seconds <- function(x) sum(trips(network = river(surface_speeds = x))$total_duration)
  expect_identical(seconds(list(gravel = 0.5, bad = Inf)), seconds(c(gravel = 0.5)))
  expect_gt(seconds(TRUE), seconds(FALSE))
  expect_gt(seconds(c(paved = 0.5)), seconds(TRUE))
})

test_that("a network says that it has road features, saved and read back", {
  network <- river_network()
  expect_true(rs_network_info(network$ptr)$road_features)
  expect_output(print(network), "edges, with street names and road features\n")
  hierarchy <- river(street_names = TRUE, car_hierarchy = TRUE)
  expect_output(print(hierarchy),
                "edges, with street names, the car hierarchy and road features\n")
  want <- trips(avoid = all_three)
  path <- tempfile(fileext = ".network")
  on.exit(unlink(path), add = TRUE)
  for (mappable in c(FALSE, TRUE)) {
    save_network(hierarchy, path, mappable = mappable)
    verify_network(path)
    loaded <- load_network(path)
    expect_identical(capture.output(print(loaded)), capture.output(print(hierarchy)))
    got <- trips(network = loaded, avoid = all_three)
    expect_identical(got$total_duration, want$total_duration)
  }
})

test_that("the cache tells the options apart", {
  dir <- tempfile("peabiru-river-cache-")
  dir.create(dir)
  on.exit(unlink(dir, recursive = TRUE), add = TRUE)
  file.copy(test_path("fixtures", "river_osm.pbf"), dir)
  said <- function(...) {
    msgs <- character()
    withCallingHandlers(
      build_network(dir, n_threads = 2, verbose = TRUE, cache = TRUE, ...),
      message = function(m) {
        msgs <<- c(msgs, conditionMessage(m))
        invokeRestart("muffleMessage")
      }
    )
    paste(msgs, collapse = "")
  }
  expect_match(said(), "there is no cache yet")
  expect_match(said(road_features = TRUE), "built with other options")
  expect_match(said(road_features = TRUE), "from the cache")
  expect_match(said(road_features = TRUE, surface_speeds = TRUE), "built with other options")
  expect_match(said(road_features = TRUE, surface_speeds = c(gravel = 0.5)),
               "built with other options")
  expect_match(said(road_features = TRUE, surface_speeds = c(gravel = 0.5)), "from the cache")
  expect_match(said(), "built with other options")
})
