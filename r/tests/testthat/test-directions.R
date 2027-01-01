# driving_directions(). The maneuvers are the core's, tested there; these
# check the R layer, and that the tables are those of the command line: the
# files spo_directions.csv and spo_directions.jsonl are what it writes for
# the four pairs below (the test directions_the_packages_compare_with of
# crates/peabiru-cli keeps them so, here and in the other packages).

columns <- c("from_id", "to_id", "step", "type", "modifier", "exit", "name", "ref",
             "destination", "destination_ref", "junction_ref", "distance", "duration",
             "bearing_before", "bearing_after", "lon", "lat")
types <- c(from_id = "character", to_id = "character", step = "integer", type = "character",
           modifier = "character", exit = "integer", name = "character", ref = "character",
           destination = "character", destination_ref = "character",
           junction_ref = "character", distance = "integer", duration = "integer",
           bearing_before = "integer", bearing_after = "integer", lon = "double",
           lat = "double")

# the pairs of the files: the last destination is far from any street
from <- function() fixture_points()[c(22, 14, 1, 1), c("id", "lon", "lat")]
to <- function() {
  rbind(fixture_points()[c(16, 5, 21), c("id", "lon", "lat")],
        data.frame(id = "far", lon = -46.9, lat = -23.9))
}
directions <- function(..., network = named_network()) {
  driving_directions(network, from(), to(), departure_datetime = departure,
                     ..., n_threads = 2)
}
written <- function() {
  read.csv(test_path("fixtures", "spo_directions.csv"), na.strings = "",
           colClasses = c(types, geometry = "character"), encoding = "UTF-8")
}
answers <- function(x) {
  enc2utf8(paste0("{\"from_id\":\"", x$from_id, "\",\"to_id\":\"", x$to_id,
                  "\",\"osrm\":", x$osrm, "}"))
}

test_that("the table is that of the command line", {
  local_output("data.frame")
  x <- directions(drop_geometry = TRUE)
  expect_identical(names(x), columns)
  expect_identical(vapply(x, typeof, ""), types)
  want <- written()
  expect_identical(x, want[columns])
  # the pair without a trip has no rows
  expect_false("far" %in% x$to_id)
  # the same whatever the threads
  expect_identical(driving_directions(named_network(), from(), to(), n_threads = 1,
                                      drop_geometry = TRUE), x)
})

test_that("the lines are those of the command line", {
  skip_if_not_installed("sf")
  local_output("data.frame")
  x <- directions()
  want <- written()
  expect_identical(names(x), c(columns, "geometry"))
  expect_identical(sf::st_drop_geometry(x), want[columns])
  expect_identical(sf::st_crs(x), sf::st_crs(4326))
  expect_true(all(sf::st_geometry_type(x) == "LINESTRING"))
  xy <- function(g) unname(sf::st_coordinates(g)[, 1:3])
  expect_identical(xy(x$geometry), xy(sf::st_as_sfc(want$geometry, crs = 4326)))
  # none
  none <- directions(max_trip_duration = 1)
  expect_identical(names(none), names(x))
  expect_identical(nrow(none), 0L)
  expect_s3_class(none, "sf")
})

test_that("format = \"osrm\" gives the texts of the command line", {
  x <- directions(format = "osrm")
  expect_identical(names(x), c("from_id", "to_id", "osrm"))
  lines <- readLines(test_path("fixtures", "spo_directions.jsonl"), encoding = "UTF-8")
  expect_identical(answers(x), lines)
  expect_identical(x$osrm[4],
                   "{\"code\":\"NoRoute\",\"message\":\"No route found between points\"}")
  # the defaults, given
  expect_identical(directions(format = "osrm", geometry = "polyline6", driving_side = "right"), x)
  left <- directions(format = "osrm", driving_side = "left")
  expect_identical(gsub("\"driving_side\":\"left\"", "\"driving_side\":\"right\"", left$osrm), x$osrm)
  expect_match(left$osrm[1], "\"driving_side\":\"left\"", fixed = TRUE)
  geojson <- directions(format = "osrm", geometry = "geojson")
  expect_match(geojson$osrm[1], "\"geometry\":{\"type\":\"LineString\",\"coordinates\":[[", fixed = TRUE)
  expect_false(identical(directions(format = "osrm", geometry = "polyline")$osrm, x$osrm))
})

test_that("with the way to the streets the durations are those of the car itineraries with the same ends", {
  local_output("data.frame")
  pts <- fixture_points()
  x <- driving_directions(named_network(), pts, pts, all_to_all = TRUE,
                          drop_geometry = TRUE, walk_speed = 5, n_threads = 2)
  trips <- detailed_itineraries(named_network(), pts, pts, mode = "CAR",
                                all_to_all = TRUE, drop_geometry = TRUE, walk_speed = 5,
                                n_threads = 2)
  pair <- paste(x$from_id, x$to_id)
  expect_identical(unique(pair), paste(trips$from_id, trips$to_id))
  expect_identical(x$type[!duplicated(pair)], rep("depart", nrow(trips)))
  # an itinerary starts and ends where find_snap() says, on streets with two
  # ways, and the directions on one-way streets too when these are nearer
  snap <- find_snap(named_network(), pts, mode = "CAR")
  usual <- function(id, rows) {
    i <- match(id, snap$point_id)
    abs(rows$lon - snap$snap_lon[i]) < 2e-7 & abs(rows$lat - snap$snap_lat[i]) < 2e-7
  }
  first <- x[!duplicated(pair), ]
  last <- x[!duplicated(pair, fromLast = TRUE), ]
  same <- usual(first$from_id, first) & usual(last$to_id, last)
  expect_identical(sum(same), 25L)
  # the seconds are those driven; an itinerary has those on foot between the
  # points and the streets too, whole at each end
  seconds <- as.vector(rowsum(x$duration, pair, reorder = FALSE))
  walk <- floor(snap$distance / (5 / 3.6))
  walk <- walk[match(first$from_id, snap$point_id)] + walk[match(last$to_id, snap$point_id)]
  expect_identical(max(walk[same]), 66)
  off <- abs((seconds + walk) / 60 - trips$total_duration)
  expect_lte(max(off[same]), 0.0501)
  expect_gt(max(off[!same]), 1)
})

test_that("a scenario of car speeds changes the durations", {
  local_output("data.frame")
  x <- directions(drop_geometry = TRUE)
  slow <- directions(drop_geometry = TRUE, carspeed_scale = 0.5)
  expect_gt(sum(slow$duration), sum(x$duration))
  # a limit in minutes drops the longer trips
  short <- directions(drop_geometry = TRUE, max_car_time = 7)
  expect_true(all(rowsum(short$duration, short$to_id) <= 7 * 60))
  expect_lt(length(unique(short$to_id)), length(unique(x$to_id)))
})

test_that("the limits are of the time driven, whatever the walk to the streets", {
  local_output("data.frame")
  pts <- fixture_points()
  all_pairs <- function(f, ...) {
    f(named_network(), pts, pts, all_to_all = TRUE, drop_geometry = TRUE, n_threads = 2, ...)
  }
  pair <- function(x) paste(x$from_id, x$to_id)
  x <- all_pairs(driving_directions)
  driven <- ave(x$duration, pair(x), FUN = sum)
  short <- all_pairs(driving_directions, max_trip_duration = 6)
  in_time <- pair(short) %in% pair(x[driven <= 360, ])
  rows <- function(x) `rownames<-`(x, NULL)
  expect_identical(rows(short[in_time, ]), rows(x[driven <= 360, ]))
  # the others go to another street than the one-way street of the destination,
  # which they do not reach in time
  place <- function(x) {
    x <- x[x$type == "arrive", ]
    stats::setNames(paste(x$lon, x$lat), pair(x))
  }
  others <- place(short[!in_time, ])
  expect_false(any(others == place(x)[names(others)]))
  expect_lte(max(rowsum(short$duration, pair(short))), 360)
  expect_identical(all_pairs(driving_directions, max_car_time = 6, walk_speed = 0.5), short)
  # the itinerary of as long a limit has that walk in it
  trips <- all_pairs(detailed_itineraries, mode = "CAR", max_trip_duration = 6, walk_speed = 0.5)
  expect_gt(length(setdiff(pair(short), pair(trips))), 50)
})

test_that("a single point is repeated, as in detailed_itineraries()", {
  local_output("data.frame")
  pts <- fixture_points()
  expect_message(
    x <- driving_directions(named_network(), pts[1, ], pts[c(5, 21), ],
                            drop_geometry = TRUE, n_threads = 2),
    "'origins' was expanded"
  )
  expect_identical(unique(x$to_id), pts$id[c(5, 21)])
  expect_error(driving_directions(named_network(), pts[1:2, ], pts[1:3, ]),
               "must either have the same number of rows")
})

test_that("a network without street names is an error", {
  expect_error(directions(network = fixture_network()),
               "built without them. Build it with build_network\\(street_names = TRUE\\)")
})

test_that("the arguments are checked", {
  expect_error(directions(format = "csv"),
               "'format' must be \"table\" or \"osrm\", not \"csv\"", fixed = TRUE)
  expect_error(directions(format = NULL), "'format'")
  expect_error(directions(format = c("table", "osrm")), "'format'")
  expect_error(directions(format = "osrm", geometry = "wkt"),
               "'geometry' must be \"polyline6\", \"polyline\" or \"geojson\", not \"wkt\"",
               fixed = TRUE)
  expect_error(directions(format = "osrm", driving_side = "both"),
               "'driving_side' must be \"right\" or \"left\", not \"both\"", fixed = TRUE)
  expect_error(directions(geometry = "polyline"),
               "'geometry' is an argument of format = \"osrm\"", fixed = TRUE)
  expect_error(directions(driving_side = "right"),
               "'driving_side' is an argument of format = \"osrm\"", fixed = TRUE)
  expect_error(directions(format = "osrm", drop_geometry = TRUE), "needs the lines")
  expect_error(directions(drop_geometry = NA), "'drop_geometry'")
  expect_error(directions(walk_speed = 0), "'walk_speed'")
  expect_error(directions(max_car_time = 0), "'max_car_time'")
  expect_error(directions(max_trip_duration = 1.5), "'max_trip_duration'")
  expect_error(directions(carspeed_scale = -1), "'carspeed_scale'")
  expect_error(directions(network = 1), "'network'")
  expect_error(driving_directions(named_network(), from(), to(), n_threads = 0), "'n_threads'")
  expect_error(driving_directions(named_network(), from(), to(), departure_datetime = "now"),
               "'departure_datetime'")
})
