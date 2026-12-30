# build_network(street_names = TRUE) and street_edges().

columns <- c("edge_id", "osm_id", "name", "ref", "destination", "destination_ref",
             "junction_ref", "highway", "class", "roundabout", "ramp", "length_m")
texts <- columns[3:8]

test_that("street_edges gives a row per id, in the order given", {
  local_output("data.frame")
  x <- street_edges(named_network(), c(172, 83, 172))
  expect_identical(names(x), columns)
  expect_identical(vapply(x, typeof, ""), c(
    edge_id = "integer", osm_id = "double", name = "character", ref = "character",
    destination = "character", destination_ref = "character",
    junction_ref = "character", highway = "character", class = "character",
    roundabout = "logical", ramp = "logical", length_m = "double"
  ))
  expect_identical(x$edge_id, c(172L, 83L, 172L))
  expect_identical(x$osm_id, c(8579499, 8579169, 8579499))
  expect_identical(x$name, c(NA, "Rua Conselheiro Furtado", NA))
  expect_identical(x$destination[2], "Cambuci;Paraiso;Aclima\u00e7\u00e3o")
  expect_identical(x$highway, c("trunk_link", "tertiary", "trunk_link"))
  expect_identical(x$class, c("OTHER", "TERTIARY", "OTHER"))
  expect_identical(x$ramp, c(TRUE, FALSE, TRUE))
  expect_identical(x$roundabout, c(FALSE, FALSE, FALSE))
  expect_equal(x$length_m, c(36.648, 32.398, 36.648))
  # no ids, no rows
  for (none in list(integer(), character(), "[]", "[ ]")) {
    y <- street_edges(named_network(), none)
    expect_identical(dim(y), c(0L, 12L))
    expect_identical(vapply(y, typeof, ""), vapply(x, typeof, ""))
  }
})

test_that("street_edges takes the edge_id_list of an itinerary", {
  skip_if_not_installed("sf")
  net <- named_network()
  pts <- fixture_points()
  trip <- detailed_itineraries(net, pts[1, ], pts[21, ], mode = "CAR",
                               osm_link_ids = TRUE, n_threads = 2)
  expect_identical(nrow(trip), 1L)
  x <- street_edges(net, trip$edge_id_list)
  ids <- as.integer(strsplit(gsub("[][ ]", "", trip$edge_id_list), ",")[[1]])
  expect_identical(x$edge_id, ids)
  expect_identical(x, street_edges(net, ids))
  expect_true("Zona Sul;Av. 23 de Maio;Zona Oeste" %in% x$destination)
  expect_true(sum(!is.na(x$name)) > 10)
  expect_identical(x$ramp, grepl("_link$", x$highway))
  # the same edges as the street network's
  e <- street_network_to_sf(net)$edges
  k <- match(ids, e$edge_index)
  expect_identical(x$osm_id, e$osm_id[k])
  expect_identical(x$class, e$street_class[k])
  expect_identical(x$length_m, e$length[k])
  # the ways of the itinerary, which lists once a way followed for several edges
  ways <- as.numeric(strsplit(gsub("[][ ]", "", trip$osm_id_list), ",")[[1]])
  expect_identical(rle(x$osm_id)$values, ways)
})

test_that("a network without street names warns and gives the rest", {
  local_output("data.frame")
  net <- fixture_network()
  expect_warning(x <- street_edges(net, c(172, 83)), "built without street names")
  y <- street_edges(named_network(), c(172, 83))
  expect_true(all(is.na(x[texts])))
  expect_identical(vapply(x, typeof, ""), vapply(y, typeof, ""))
  expect_false(any(x$ramp))
  same <- setdiff(columns, c(texts, "ramp"))
  expect_identical(x[same], y[same])
  # and nothing is said of a network that has them
  expect_no_warning(street_edges(named_network(), 0))
  # printing says which is which
  expect_true(any(grepl("edges, with street names$", capture.output(print(named_network())))))
  expect_false(any(grepl("street names", capture.output(print(net)))))
})

test_that("street_edges checks its arguments", {
  net <- named_network()
  n <- rs_network_info(net$ptr)$edges
  expect_error(street_edges(net, c(1, n)),
               paste0("edge_ids: ", n, " \\(number 2 of the list\\) is not an edge of the network"))
  expect_error(street_edges(net, paste0("[1, ", n, "]")), "is not an edge of the network")
  expect_error(street_edges(net, -1), "'edge_ids' failed: Element 1 is not >= 0")
  expect_error(street_edges(net, 1.5), "'edge_ids' failed: .*not close to an integer")
  expect_error(street_edges(net, c(1, NA)), "'edge_ids' failed: Contains missing values")
  expect_error(street_edges(net, NA_character_), "'edge_ids' failed: Contains missing values")
  expect_error(street_edges(net, NULL), "'edge_ids' failed: .*not 'NULL'")
  expect_error(street_edges(net, TRUE), "'edge_ids' failed: Must be of type 'integerish'")
  expect_error(street_edges(net, "1, 2"), "'edge_ids' failed: Must be whole numbers, or one string")
  expect_error(street_edges(net, "[1, 2.5]"), "'edge_ids' failed: Must be whole numbers, or one string")
  expect_error(street_edges(net, "[99999999999]"), "'edge_ids' failed: .*not in integer range")
  expect_error(street_edges(net, c("[1]", "[2]")), "'edge_ids' failed: Must have length 1")
  expect_error(street_edges(list(), 1), "peabiru_network")
  expect_error(build_network(fixture_path(), street_names = NA), "street_names")
  expect_error(build_network(fixture_path(), street_names = "yes"), "street_names")
})

test_that("street names are saved with the network, and change no route", {
  local_output("data.frame")
  net <- named_network()
  plain <- fixture_network()
  path <- tempfile(fileext = ".network")
  on.exit(unlink(path), add = TRUE)
  save_network(net, path)
  expect_identical(readBin(path, "raw", 9)[9], as.raw(2))
  loaded <- load_network(path)
  expect_identical(capture.output(print(loaded)), capture.output(print(net)))
  ids <- seq_len(rs_network_info(net$ptr)$edges) - 1
  expect_identical(street_edges(loaded, ids), street_edges(net, ids))
  # without names, the format of before
  save_network(plain, path)
  expect_identical(readBin(path, "raw", 9)[9], as.raw(1))
  expect_warning(street_edges(load_network(path), 0), "without street names")

  pts <- fixture_points()
  matrix_of <- function(n) travel_time_matrix(n, pts, pts, mode = "CAR", n_threads = 2)
  expect_identical(matrix_of(net), matrix_of(plain))
})

test_that("the cache of a network tells street names apart", {
  dir <- tempfile("peabiru-names-")
  dir.create(dir)
  on.exit(unlink(dir, recursive = TRUE), add = TRUE)
  file.copy(file.path(fixture_path(), c("spo_osm.pbf", "spo_gtfs.zip")), dir)
  said <- function(...) {
    msgs <- character()
    net <- withCallingHandlers(
      build_network(dir, n_threads = 2, verbose = TRUE, cache = TRUE, ...),
      message = function(m) {
        msgs <<- c(msgs, conditionMessage(m))
        invokeRestart("muffleMessage")
      }
    )
    list(text = paste(msgs, collapse = ""), names = rs_network_info(net$ptr)$street_names)
  }
  expect_match(said()$text, "there is no cache yet")
  on <- said(street_names = TRUE)
  expect_match(on$text, "built with other options \\(now street_names=true\\)")
  expect_true(on$names)
  on <- said(street_names = TRUE)
  expect_match(on$text, "from the cache")
  expect_true(on$names)
  off <- said()
  expect_match(off$text, "built with other options")
  expect_false(off$names)
})

test_that("a public transport scenario keeps the street names", {
  net <- named_network()
  s <- apply_transit_scenario(net, add_stops(data.frame(stop_id = "new", lon = -46.6335, lat = -23.5505)))
  ids <- c(83, 172)
  x <- expect_no_warning(street_edges(s, ids))
  expect_true("Rua Conselheiro Furtado" %in% x$name)
})
