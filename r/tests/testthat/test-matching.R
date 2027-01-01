# match_trace() and read_trace(). The matching is the core's, tested there;
# these check the R layer, and that the tables are those of the command line:
# the files spo_match_*.csv and spo_match.jsonl are what it writes for the
# traces of spo_ride.gpx (the test matches_the_packages_compare_with of
# crates/peabiru-cli keeps them so, here and in the other packages).

ride_file <- function() test_path("fixtures", "spo_ride.gpx")
# the last trace is far from any street
matched <- function(..., trace = ride_file(), network = named_network(), n_threads = 2) {
  expect_warning(
    x <- match_trace(network, trace, ..., n_threads = n_threads),
    "1 trace(s) follow no street that a car may use: \"far\".", fixed = TRUE
  )
  x
}
written <- function(table) {
  types <- c(trace_id = "character", matched = "logical", osm_id = "double",
             edge_ids = "character", modifier = "character", exit = "integer",
             name = "character", ref = "character", destination = "character",
             destination_ref = "character", junction_ref = "character",
             geometry = "character")
  file <- test_path("fixtures", paste0("spo_match_", table, ".csv"))
  read.csv(file, na.strings = "", encoding = "UTF-8", check.names = FALSE,
           colClasses = types[intersect(names(types), names(read.csv(file, nrows = 1)))])
}
# a line along two streets of the sample, and the points of it
two <- data.frame(lon = c(-46.62965, -46.63306), lat = c(-23.55601, -23.55597))
line <- function(...) sf::st_linestring(as.matrix(two))
new_dir <- function() {
  dir <- tempfile("traces")
  dir.create(dir)
  dir
}
traces_of <- function(x) {
  x <- suppressWarnings(match_trace(fixture_network(), x, output = "points", n_threads = 2))
  unique(x$trace_id)
}

test_that("the tables are those of the command line", {
  local_output("data.frame")
  for (table in c("route", "points", "directions")) {
    want <- written(table)
    x <- matched(output = table, drop_geometry = TRUE)
    expect_identical(x, want[setdiff(names(want), "geometry")], label = table)
    # the same whatever the threads
    expect_identical(matched(output = table, drop_geometry = TRUE, n_threads = 1), x)
  }
  # a gap, and the trace on no street
  route <- matched(drop_geometry = TRUE)
  expect_identical(route$matched[route$trace_id %in% c("2", "far")], c(TRUE, FALSE, TRUE, FALSE))
  expect_true(all(is.na(route$duration) == !route$matched))
  expect_true(all((route$edge_ids == "[]") == !route$matched))
  # the points are as given, with no geometry
  expect_identical(matched(output = "points"), matched(output = "points", drop_geometry = TRUE))
})

test_that("the lines are those of the command line", {
  skip_if_not_installed("sf")
  local_output("data.frame")
  xy <- function(g) unname(sf::st_coordinates(g)[, 1:3])
  for (table in c("route", "directions")) {
    want <- written(table)
    x <- matched(output = table)
    expect_identical(names(x), names(want))
    expect_identical(sf::st_drop_geometry(x), want[setdiff(names(want), "geometry")])
    expect_identical(sf::st_crs(x), sf::st_crs(4326))
    expect_true(all(sf::st_geometry_type(x) == "LINESTRING"))
    expect_identical(xy(x$geometry), xy(sf::st_as_sfc(want$geometry, crs = 4326)))
  }
  # directions of a trace on no street: no rows
  far <- data.frame(lon = c(-46.9, -46.91), lat = c(-23.9, -23.9))
  expect_warning(none <- match_trace(named_network(), far, output = "directions", n_threads = 2),
                 "1 trace(s) follow no street that a car may use: \"1\".", fixed = TRUE)
  expect_identical(names(none), names(x))
  expect_identical(nrow(none), 0L)
  expect_s3_class(none, "sf")
})

test_that("format = \"osrm\" gives the texts of the command line", {
  osrm <- function(...) matched(output = "directions", format = "osrm", ...)
  x <- osrm()
  expect_identical(names(x), c("trace_id", "osrm"))
  lines <- readLines(test_path("fixtures", "spo_match.jsonl"), encoding = "UTF-8")
  expect_identical(enc2utf8(paste0("{\"trace_id\":\"", x$trace_id, "\",\"osrm\":", x$osrm, "}")),
                   lines)
  expect_identical(x$osrm[4], "{\"code\":\"NoMatch\",\"message\":\"Could not match the trace.\"}")
  expect_identical(osrm(geometry = "polyline6", driving_side = "right"), x)
  left <- osrm(geometry = "geojson", driving_side = "left")
  expect_match(left$osrm[1], "\"driving_side\":\"left\"", fixed = TRUE)
  expect_match(left$osrm[1], "\"type\":\"LineString\"", fixed = TRUE)
})

test_that("read_trace() gives the points of a file, which match_trace() takes", {
  local_output("data.frame")
  x <- read_trace(ride_file())
  expect_identical(names(x), c("trace_id", "point", "lon", "lat"))
  expect_identical(vapply(x, typeof, ""),
                   c(trace_id = "character", point = "integer", lon = "double", lat = "double"))
  want <- written("points")
  expect_identical(x, want[names(x)])
  expect_identical(matched(trace = x, drop_geometry = TRUE), matched(drop_geometry = TRUE))
  # the traces come in the order they first appear, whatever the rows
  # between, and the points in the order of the rows
  mixed <- x[order(x$point, match(x$trace_id, unique(x$trace_id))), ]
  expect_identical(matched(trace = mixed, drop_geometry = TRUE), matched(drop_geometry = TRUE))

  dir <- new_dir()
  csv <- file.path(dir, "ride.csv")
  write.csv(x, csv, row.names = FALSE, fileEncoding = "UTF-8")
  expect_identical(read_trace(csv), x)
  # with the names of the rows, which have no name in the header
  write.csv(x, csv, fileEncoding = "UTF-8")
  expect_identical(read_trace(csv), x)
  write.table(x, csv, sep = ",", fileEncoding = "UTF-8")
  expect_identical(read_trace(csv), x)
  # an id is the text of the file, and one alone is "1"
  writeLines(c("trace_id,lon,lat", "007,1,2", "NA,3,4", "007,5,6"), csv)
  expect_identical(read_trace(csv)$trace_id, c("007", "007", "NA"))
  writeLines(c("lat,lon", "2,1", "4,3"), csv)
  expect_identical(read_trace(csv), data.frame(trace_id = "1", point = 1:2, lon = c(1, 3), lat = c(2, 4)))

  kml <- file.path(dir, "ride.KML")
  writeLines(c("<kml><Placemark><name>a</name><LineString><coordinates>1,2,0 3,4,0",
               "</coordinates></LineString></Placemark></kml>"), kml)
  expect_identical(read_trace(kml), data.frame(trace_id = "a", point = 1:2, lon = c(1, 3), lat = c(2, 4)))
})

test_that("the line of a car itinerary gives its edges back", {
  skip_if_not_installed("sf")
  local_output("data.frame")
  pts <- fixture_points()
  trip <- detailed_itineraries(fixture_network(), pts[1, ], pts[21, ], mode = "CAR",
                               osm_link_ids = TRUE, n_threads = 2)
  x <- match_trace(fixture_network(), trip, gps_accuracy = 5, n_threads = 2)
  expect_identical(x$edge_ids, trip$edge_id_list)
  # the lines alone, in any CRS
  utm <- sf::st_transform(sf::st_geometry(trip), 31983)
  expect_message(y <- match_trace(fixture_network(), utm, gps_accuracy = 5, n_threads = 2), "31983")
  expect_identical(y$edge_ids, x$edge_ids)
  expect_error(match_trace(fixture_network(), sf::st_set_crs(utm, NA)), "'trace' has no coordinate")
})

test_that("lines have the ids of their features", {
  skip_if_not_installed("sf")
  lines <- sf::st_sfc(line(), line(), line(), crs = 4326)
  expect_identical(traces_of(lines), c("1", "2", "3"))
  expect_identical(traces_of(sf::st_sf(id = c(7, NA, 1e5), name = "b", geometry = lines)),
                   c("7", "b", "100000"))
  expect_identical(
    traces_of(sf::st_sf(trace_id = c(NA, "x", " "), id = c("y", "z", NA),
                        name = factor(c("p", "q", "r")), geometry = lines)),
    c("y", "x", "r")
  )
  # two lines of one feature, and a feature with none
  several <- sf::st_sf(
    id = c("p", "a", "b"),
    geometry = sf::st_sfc(sf::st_point(c(1, 2)),
                          sf::st_multilinestring(list(as.matrix(two), as.matrix(two))),
                          sf::st_geometrycollection(list(line())), crs = 4326)
  )
  expect_warning(x <- match_trace(fixture_network(), several, output = "points", n_threads = 2),
                 "1 geometry(ies) of 'trace' other than lines are left out", fixed = TRUE)
  expect_identical(unique(x$trace_id), c("a", "a/2", "b"))
  expect_error(match_trace(fixture_network(), several[1, ]), "'trace' has no lines")
  expect_error(match_trace(fixture_network(), several[0, ]), "'trace' has no lines")
})

test_that("a GeoJSON file gives the ids of the command line", {
  local_output("data.frame")
  feature <- function(own, properties) {
    paste0("{\"type\":\"Feature\",", own, "\"properties\":", properties,
           ",\"geometry\":{\"type\":\"LineString\",\"coordinates\":[[1,2],[3,4,5]]}}")
  }
  write <- function(...) {
    file <- file.path(new_dir(), "lines.geojson")
    writeLines(paste0("{\"type\":\"FeatureCollection\",\"features\":[", paste(..., sep = ","), "]}"), file)
    file
  }
  ids <- function(...) unique(read_trace(write(...))$trace_id)
  # as in the test traces_that_are_on_no_street of the command line
  expect_identical(ids(feature("", "{\"name\":\"a\",\"id\":\" \",\"trace_id\":\"b\"}"),
                       feature("\"id\":\"c\",", "{\"name\":\"a\"}"),
                       feature("\"id\":8,", "{\"name\":\"a\",\"id\":9.0}"),
                       feature("", "{\"name\":\"a\",\"id\":null}"),
                       feature("", "{\"id\":1.5}"), feature("", "null")),
                   c("b", "c", "9", "a", "1.5", "6"))
  expect_identical(ids(feature("", "{\"id\":\"2024-05-01\"}"),
                       feature("", "{\"id\":\"2024-05-02\"}")), c("2024-05-01", "2024-05-02"))
  x <- read_trace(write(feature("", "{}")))
  expect_identical(x, data.frame(trace_id = "1", point = 1:2, lon = c(1, 3), lat = c(2, 4)))
})

test_that("the geometries of a file that are no lines are left out", {
  local_output("data.frame")
  file <- file.path(new_dir(), "lines.json")
  writeLines(paste0("{\"type\":\"GeometryCollection\",\"geometries\":[{\"type\":\"Point\",\"coordinates\":[1,2]},",
                    "{\"type\":\"MultiLineString\",\"coordinates\":[[[1,2],[3,4]],[],[[5,6]]]}]}"), file)
  expect_warning(x <- read_trace(file), "1 geometry\\(ies\\) of .*lines.json other than lines are left out")
  expect_identical(x, data.frame(trace_id = c("1", "1", "1/2"), point = c(1L, 2L, 1L),
                                 lon = c(1, 3, 5), lat = c(2, 4, 6)))
})

test_that("a GeoJSON file in another system is converted", {
  local_output("data.frame")
  # 'two' in SIRGAS 2000 / UTM zone 23S, by PROJ 9.8.1
  file <- file.path(new_dir(), "utm.geojson")
  writeLines(paste0("{\"type\":\"LineString\",\"coordinates\":[[333667.479043,7393982.391736],",
                    "[333319.317597,7393982.859061]],\"crs\":{\"type\":\"name\",\"properties\":",
                    "{\"name\":\"urn:ogc:def:crs:EPSG::31983\"}}}"), file)
  x <- read_trace(file)
  expect_lt(max(abs(x[c("lon", "lat")] - two)), 1e-7)
})

test_that("files that are no traces are errors", {
  dir <- new_dir()
  fails <- function(name, text, message) {
    file <- file.path(dir, name)
    writeLines(text, file)
    expect_error(read_trace(file), message, fixed = TRUE)
    expect_error(match_trace(fixture_network(), file, drop_geometry = TRUE), message, fixed = TRUE)
  }
  fails("bad.gpx", "<gpx><trk></gpx>", "bad.gpx: byte 11: </gpx> closes <trk>")
  fails("bad.kml", "<kml/>", "there are no lines")
  fails("bad.kmz", "PK", "unzip it")
  fails("a.json", "{", "not JSON")
  fails("b.json", "{}", "not GeoJSON: a geometry of no known type")
  # what names another file or an address is not read, nor is that
  fails("vrt.geojson", "<OGRVRTDataSource><OGRVRTLayer name=\"a\"/></OGRVRTDataSource>",
        "vrt.geojson: byte 1: not JSON")
  with_crs <- function(crs) {
    paste0("{\"type\":\"LineString\",\"coordinates\":[[1,2],[3,4]],\"crs\":", crs, "}")
  }
  fails("link.geojson", with_crs("{\"type\":\"link\",\"properties\":{\"href\":\"http://127.0.0.1:9/crs\"}}"),
        "the crs is a link, which is not followed")
  fails("nz.geojson", with_crs("{\"type\":\"name\",\"properties\":{\"name\":\"EPSG:2193\"}}"),
        "the crs is 'EPSG:2193', which is not supported")
  fails("ride.fit", "x", "must be a .gpx, .kml, .geojson, .json or .csv file")
  fails("a.csv", c("lon,lat", "1,2", "1,"), "A coordinate is missing in row 2")
  fails("b.csv", c("lon,lat", "1,x"), "lat \"x\" of row 1 is not a number")
  fails("c.csv", c("trace_id,lon,lat", " ,1,2"), "The trace_id is missing in row 1")
  fails("d.csv", "lon,lat", "has no points")
  fails("e.csv", c("id,lat", "1,2"), "there is no column 'lon'")
  fails("comma.csv", c("lon,lat", "-46,62,-23,55"), "row 1 has 4 fields and the header 2 fields")
  fails("short.csv", c("lon,lat", "1,2", "3"), "row 2 has 1 field and the header 2 fields")
  fails("one.csv", c("lon,lat", "\"1\",1,2", "3,4"), "row 2 has 2 fields and the header 2 fields")
  fails("numbers.csv", c("lon,lat", "1,1,2", "2,3,4"), "row 1 has 3 fields and the header 2 fields")
  fails("two.csv", c("lon,lat,lon", "1,2,3"), "there are two columns 'lon'")
  expect_error(read_trace(file.path(dir, "none.gpx")), "the file cannot be read")
  expect_error(read_trace(file.path(dir, "none.csv")), "the file cannot be read")
  expect_error(read_trace(1), "'path'")
  expect_error(read_trace(c("a.gpx", "b.gpx")), "'path'")
})

test_that("a network without street names gives no directions", {
  expect_error(match_trace(fixture_network(), two, output = "directions"),
               "built without them. Build it with build_network\\(street_names = TRUE\\)")
  expect_identical(nrow(match_trace(fixture_network(), two, drop_geometry = TRUE, n_threads = 2)), 1L)
})

test_that("radius, gps_accuracy and the scenario are used", {
  local_output("data.frame")
  x <- match_trace(fixture_network(), two, drop_geometry = TRUE, n_threads = 2)
  slow <- match_trace(fixture_network(), two, drop_geometry = TRUE, carspeed_scale = 0.5, n_threads = 2)
  expect_gt(slow$duration, x$duration)
  expect_identical(slow$edge_ids, x$edge_ids)
  aside <- transform(two, lat = lat + 0.0002)
  near <- function(radius) {
    suppressWarnings(match_trace(fixture_network(), aside, radius = radius, gps_accuracy = 1,
                                 drop_geometry = TRUE, n_threads = 2))$matched
  }
  expect_false(any(near(1)))
  expect_true(all(near(60)))
})

test_that("the arguments are checked", {
  fails <- function(message, ...) {
    args <- list(...)
    # without lines, package 'sf' is not needed; the format "osrm" has none of its own
    defaults <- list(network = named_network(), trace = two,
                     drop_geometry = is.null(args$format))
    args <- c(args, defaults[setdiff(names(defaults), names(args))])
    expect_error(do.call(match_trace, args), message, fixed = TRUE)
  }
  fails("mode \"WALK\" in match_trace() is not supported by peabiru", mode = "WALK")
  fails("'mode'", mode = c("CAR", "WALK"))
  fails("'radius'", radius = 0)
  fails("'radius'", radius = 1001)
  fails("'radius'", radius = NA_real_)
  fails("'gps_accuracy'", gps_accuracy = -1)
  fails("Element 1 is not >= 0.01", gps_accuracy = 1e-200)
  fails("'gps_accuracy'", gps_accuracy = "10")
  fails("'output' must be \"route\", \"points\" or \"directions\", not \"table\"", output = "table")
  fails("'format' must be \"table\" or \"osrm\"", format = "csv")
  fails("it goes with output = \"directions\", not \"route\"", format = "osrm")
  fails("it goes with output = \"directions\", not \"points\"", format = "osrm", output = "points")
  fails("needs the lines", format = "osrm", output = "directions", drop_geometry = TRUE)
  fails("'geometry' is an argument of format = \"osrm\"", geometry = "polyline")
  fails("'driving_side' is an argument of format = \"osrm\"", driving_side = "left")
  fails("'drop_geometry'", drop_geometry = NA)
  fails("'carspeed_scale'", carspeed_scale = -1)
  fails("'n_threads'", n_threads = 0)
  fails("'verbose'", verbose = NA)
  fails("'network'", network = 1)
  fails("'trace' must be the path of a file", trace = 1)
  fails("missing elements {'lat'}", trace = two["lon"])
  fails("'trace$lon'", trace = transform(two, lon = as.character(lon)))
  fails("'trace' has no points", trace = two[0, ])
  fails("A coordinate is missing in row 2 of 'trace'", trace = transform(two, lat = c(1, NA)))
  fails("The trace_id is missing in row 1", trace = transform(two, trace_id = c(NA, "a")))
  fails("point 2 of trace \"1\" is not a place in degrees", trace = transform(two, lat = c(1, 95)))
  # a mode in any case, and ids that are numbers
  expect_identical(match_trace(named_network(), transform(two, trace_id = 1e5), mode = "car",
                               drop_geometry = TRUE, n_threads = 2)$trace_id, "100000")
})

test_that("ids that are numbers are told apart", {
  ids <- function(id) {
    x <- data.frame(lon = c(1, 2, 3), lat = 1)
    x$trace_id <- id
    assign_trace(x)$ids
  }
  expect_identical(ids(c(7L, 7L, -8L)), c("7", "-8"))
  expect_identical(ids(c(1e5, 2^53 - 1, 0.5)), c("100000", "9007199254740991", "0.5"))
  expect_identical(ids(factor(c("b", "a", "b"))), c("b", "a"))
  expect_error(ids(c(1, 2^53, 3)), "the number 9007199254740992, too large to be exact")
  expect_error(ids(c(1, -Inf, 3)), "An id of 'trace' is the number -Inf, too large")
  for (none in list(NA, NA_character_, " ")) {
    expect_error(ids(c("a", "b", none)), "The trace_id is missing in row 3")
  }
  for (none in list(NaN, NA, NA_real_, NA_character_, " ")) {
    expect_error(ids(rep(none, 3)), "The trace_id is missing in row 1")
  }
  expect_error(ids(c(1, NaN, 3)), "The trace_id is missing in row 2")

  # integer64 as its bits, with no package loaded for it: 2^53, 2^53 + 1, -3
  raw <- readBin(as.raw(c(0, 0, 0, 0, 0, 0, 0x20, 0, 1, 0, 0, 0, 0, 0, 0x20, 0,
                          0xfd, rep(0xff, 7))), "double", 3, endian = "little")
  exact <- structure(raw, class = "integer64")
  expect_identical(ids(exact), c("9007199254740992", "9007199254740993", "-3"))
  expect_identical(id_text(exact, "trace", 2L), "9007199254740993")
  least <- readBin(as.raw(c(rep(0, 7), 0x80)), "double", 1, endian = "little")
  expect_error(ids(structure(c(raw[1:2], least), class = "integer64")),
               "The trace_id is missing in row 3")
  # a column whose name starts the same is another
  other <- data.frame(lon = 1:2, lat = 1, trace_id_of = c("a", "b"))
  expect_identical(assign_trace(other)$ids, "1")
})

test_that("integer64 ids of the packages that make them are exact", {
  skip_if_not_installed("bit64")
  id <- bit64::as.integer64(c("9007199254740993", "9007199254740993", "-9223372036854775807"))
  x <- data.frame(lon = 1:3, lat = 1)
  x$trace_id <- id
  want <- c("9007199254740993", "-9223372036854775807")
  expect_identical(assign_trace(x)$ids, want)
  x$trace_id[2] <- bit64::NA_integer64_
  expect_error(assign_trace(x), "The trace_id is missing in row 2")
  skip_if_not_installed("data.table")
  text <- "trace_id,lon,lat\n9007199254740993,1,1\n9007199254740993,2,1\n-9223372036854775807,3,1\n"
  expect_identical(assign_trace(data.table::fread(text = text))$ids, want)
})

test_that("the ids of lines are numbers too", {
  skip_if_not_installed("sf")
  line <- sf::st_linestring(rbind(c(1, 2), c(3, 4)))
  point <- sf::st_point(c(1, 2))
  ids <- function(...) {
    suppressWarnings(assign_trace(sf::st_sf(..., geometry = sf::st_sfc(line, point, line, crs = 4326)))$ids)
  }
  # NaN is no id, and one that is not needed is not looked at
  expect_identical(ids(id = c(NaN, 1, 5), name = c("a", "b", "c")), c("a", "5"))
  expect_identical(ids(id = c(1, Inf, 5), name = c(Inf, 1, 1)), c("1", "5"))
  expect_error(ids(id = c(1, 1, 2^60)), "too large to be exact")
  expect_identical(ids(id = structure(c(0, 0, 0), class = "integer64"), name = 1:3), c("1", "2"))
})
